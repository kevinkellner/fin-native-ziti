//! The per-service local forwarder. OpenZiti services are dial-only, so the app reaches one by
//! dialing it through the SDK and speaking to the resulting socket; this module puts a plain
//! 127.0.0.1 listener in front of that dial, letting every existing transport (libcurl's HTTPS
//! client, the plaintext stream) keep its own URL shape against `http://127.0.0.1:<port>`.
//!
//! The workers are started through `plx_base::task::spawn_small`, the process-wide spawn
//! discipline, never a raw `thread::spawn`. Blocking socket IO lives here, in a transport, the
//! same place `plx_net`'s stream does it — never in a machine.

use crate::sdk;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const ACCEPT_POLL_MS: i32 = 250;

/// A running forwarder for one Ziti service.
#[derive(Debug)]
pub struct Tunnel {
    listener: i32,
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Tunnel {
    /// Bind 127.0.0.1:`port` (0 = an ephemeral port) and start the accept loop that dials
    /// `service` on the context `ctx` for every accepted local socket.
    pub fn start(ctx: u32, service: &str, port: u16) -> io::Result<Tunnel> {
        if !sdk::available() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "libziti is not loaded",
            ));
        }
        let listener = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
        if listener < 0 {
            return Err(io::Error::last_os_error());
        }
        let one: libc::c_int = 1;
        unsafe {
            libc::setsockopt(
                listener,
                libc::SOL_SOCKET,
                libc::SO_REUSEADDR,
                &one as *const _ as *const libc::c_void,
                std::mem::size_of_val(&one) as libc::socklen_t,
            )
        };
        let addr = libc::sockaddr_in {
            sin_family: libc::AF_INET as libc::sa_family_t,
            sin_port: port.to_be(),
            sin_addr: libc::in_addr {
                s_addr: Ipv4Addr::LOCALHOST.to_bits().to_be(),
            },
            sin_zero: [0; 8],
        };
        let r = unsafe {
            libc::bind(
                listener,
                &addr as *const _ as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        };
        if r < 0 {
            let e = io::Error::last_os_error();
            unsafe { libc::close(listener) };
            return Err(e);
        }
        if unsafe { libc::listen(listener, 16) } < 0 {
            let e = io::Error::last_os_error();
            unsafe { libc::close(listener) };
            return Err(e);
        }
        let bound = bound_port(listener)?;
        let stop = Arc::new(AtomicBool::new(false));
        let service = service.to_string();
        let flag = stop.clone();
        let accepted = plx_base::task::spawn_small("ziti-tunnel-accept", move || {
            accept_loop(listener, ctx, service, flag)
        });
        if !accepted {
            unsafe { libc::close(listener) };
            return Err(io::Error::new(
                io::ErrorKind::Other,
                "no worker thread for the ziti accept loop",
            ));
        }
        Ok(Tunnel {
            listener,
            port: bound,
            stop,
        })
    }

    /// The base URL the client uses while this forwarder is up.
    pub fn local_base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The port actually bound (the one `start` was asked for, or the ephemeral one chosen).
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        unsafe { libc::close(self.listener) };
    }
}

fn bound_port(listener: i32) -> io::Result<u16> {
    let mut addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    if unsafe {
        libc::getsockname(
            listener,
            &mut addr as *mut _ as *mut libc::sockaddr,
            &mut len,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(u16::from_be(addr.sin_port))
}

fn accept_loop(listener: i32, ctx: u32, service: String, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Acquire) {
        let mut pfd = libc::pollfd {
            fd: listener,
            events: libc::POLLIN,
            revents: 0,
        };
        let r = unsafe { libc::poll(&mut pfd, 1, ACCEPT_POLL_MS) };
        if r <= 0 {
            continue;
        }
        let fd = unsafe { libc::accept(listener, std::ptr::null_mut(), std::ptr::null_mut()) };
        if fd < 0 {
            continue;
        }
        let service = service.clone();
        // One worker per connection, pumping both directions until either side closes.
        plx_base::task::spawn_small("ziti-tunnel-pump", move || pump(fd, ctx, &service));
    }
}

/// Forward bytes between the local socket `fd` and a Ziti connection to `service` until both sides
/// are done. `poll` multiplexes the two blocking fds in this one worker.
fn pump(fd: i32, ctx: u32, service: &str) {
    let zfd = match sdk::connect(ctx, service) {
        Ok(zfd) => zfd,
        Err(_) => {
            unsafe { libc::close(fd) };
            return;
        }
    };
    let mut fds = [
        libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: zfd,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    // A side that has seen EOF stops being polled for read but stays open for the other
    // direction's writes.
    let mut open = [true, true];
    loop {
        if !open[0] && !open[1] {
            break;
        }
        for (i, p) in fds.iter_mut().enumerate() {
            p.events = if open[i] { libc::POLLIN } else { 0 };
            p.revents = 0;
        }
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if r < 0 {
            break;
        }
        for i in 0..2 {
            if !open[i] || fds[i].revents == 0 {
                continue;
            }
            let (from, to) = if i == 0 { (fd, zfd) } else { (zfd, fd) };
            let mut buf = [0u8; 16 * 1024];
            let n = unsafe { libc::read(from, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n > 0 {
                let mut off = 0;
                while off < n as usize {
                    let w = unsafe {
                        libc::write(
                            to,
                            buf.as_ptr().add(off) as *const libc::c_void,
                            n as usize - off,
                        )
                    };
                    if w <= 0 {
                        open[0] = false;
                        open[1] = false;
                        break;
                    }
                    off += w as usize;
                }
            } else {
                // EOF or error on this side: half-close the other and stop reading here.
                open[i] = false;
                unsafe { libc::shutdown(to, libc::SHUT_WR) };
            }
        }
    }
    sdk::close_socket(zfd);
    unsafe { libc::close(fd) };
}

/// The loopback address the forwarder listens on, for messages that name it.
pub fn loopback_addr(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Without the SDK on the host loader path the forwarder refuses to start instead of dialing.
    #[test]
    fn tunnel_refused_without_sdk() {
        assert!(!sdk::ensure_loaded(None));
        let e = Tunnel::start(0, "jellyfin", 0).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn loopback_address_is_127_0_0_1() {
        assert_eq!(loopback_addr(18096).to_string(), "127.0.0.1:18096");
    }
}

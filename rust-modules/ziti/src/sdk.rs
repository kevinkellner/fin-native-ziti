//! The OpenZiti C SDK (`libziti`, the `ziti-sdk-c` high-level API of `ziti/zitilib.h`), linked
//! **statically into the app**: no other component on the television uses libziti, so a shared
//! library would only add a DT_NEEDED the app must ship itself. `docs/openziti.md` and
//! `ci/build-ziti.sh` build `libziti.a` for webOS with the NDK and the Makefile links it into the
//! final binary, exactly like the bundled FFmpeg/libass archives — no `dlopen`, no runtime file.
//!
//! The link is behind the cargo feature `link-static` (the ARM app build enables it, so
//! [`available`] is a compile-time fact there). Host builds and unit tests do not enable it and
//! get stub symbols instead, so they link without the archive and the wrappers report the SDK
//! unavailable — the same refusal the runtime-bound version gave on a machine without the library.
//!
//! Only the high-level (`Ziti_*`) API is bound: it presents a Ziti connection as a plain file
//! descriptor, which is what [`crate::tunnel`] pumps. The callback-based low-level API
//! (`ziti_dial`/`ziti_write`) needs a uv loop this app does not run.

use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};

// ziti/zitilib.h: ziti_handle_t is uint32_t, ziti_socket_t is int on *nix.
type ZitiHandle = u32;
type ZitiSocket = c_int;

// ziti/errors.h.
pub const ZITI_OK: c_int = 0;
pub const ZITI_JWT_INVALID: c_int = -3;
pub const ZITI_INVALID_CONFIG: c_int = -13;
pub const ZITI_TIMEOUT: c_int = -20;
pub const ZITI_INVALID_STATE: c_int = -22;
pub const ZITI_PARTIALLY_AUTHENTICATED: c_int = -31;
pub const ZITI_EXTERNAL_LOGIN_REQUIRED: c_int = -39;

// ziti/enums.h: ziti_enroll_mode.
const ZITI_ENROLL_TOKEN: c_int = 2;

// socket(2) on Linux.
const SOCK_STREAM: c_int = 1;

// ---- libziti: linked statically with `link-static`, stubbed without it ----
//
// With `link-static` the symbols come from the `libziti.a` the Makefile links into the binary
// (`extern "C"` declarations, link-time checked). Without it (host builds, unit tests) the stubs
// below answer every call with an error, so no archive is needed and [`available`] is false.
#[cfg(feature = "link-static")]
#[allow(non_snake_case)] // the C symbols are `Ziti_*`; the wrapper names keep them
mod ffi {
    use super::*;
    extern "C" {
        pub fn Ziti_lib_init();
        pub fn Ziti_last_error() -> *const c_char;
        pub fn Ziti_enroll_identity(
            jwt: *const c_char,
            key: *const c_char,
            cert: *const c_char,
            id_json: *mut *mut c_char,
            id_json_len: *mut c_ulong,
        ) -> c_int;
        pub fn Ziti_enroll_with_idp(
            controller: *const c_char,
            mode: c_int,
            idp: *const c_char,
            pending: *mut u32,
            id_json: *mut *mut c_char,
            id_json_len: *mut c_ulong,
        ) -> c_int;
        pub fn Ziti_enroll_login_url(pending: u32) -> *const c_char;
        pub fn Ziti_enroll_continue(
            pending: u32,
            timeout_ms: c_int,
            id_json: *mut *mut c_char,
            id_json_len: *mut c_ulong,
        ) -> c_int;
        pub fn Ziti_enroll_cancel(pending: u32) -> c_int;
        pub fn Ziti_load_context_with_timeout(
            h: *mut ZitiHandle,
            identity: *const c_char,
            timeout_ms: c_int,
        ) -> c_int;
        pub fn Ziti_get_ext_signers(ztx: ZitiHandle) -> *const *const c_char;
        pub fn Ziti_login_external(ztx: ZitiHandle, signer_name: *const c_char) -> *mut c_char;
        pub fn Ziti_login_with_token(ztx: ZitiHandle, token: *const c_char) -> c_int;
        pub fn Ziti_wait_for_auth(ztx: ZitiHandle, timeout_ms: c_int) -> c_int;
        pub fn Ziti_socket(ty: c_int) -> ZitiSocket;
        pub fn Ziti_connect(
            socket: ZitiSocket,
            ztx: ZitiHandle,
            service: *const c_char,
            terminator: *const c_char,
        ) -> c_int;
        pub fn Ziti_close(socket: ZitiSocket) -> c_int;
    }
}

#[cfg(not(feature = "link-static"))]
#[allow(non_snake_case)] // stubs mirror the C symbols
mod ffi {
    use super::*;
    pub unsafe fn Ziti_lib_init() {}
    pub unsafe fn Ziti_last_error() -> *const c_char {
        std::ptr::null()
    }
    pub unsafe fn Ziti_enroll_identity(
        _: *const c_char,
        _: *const c_char,
        _: *const c_char,
        _: *mut *mut c_char,
        _: *mut c_ulong,
    ) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_enroll_with_idp(
        _: *const c_char,
        _: c_int,
        _: *const c_char,
        _: *mut u32,
        _: *mut *mut c_char,
        _: *mut c_ulong,
    ) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_enroll_login_url(_: u32) -> *const c_char {
        std::ptr::null()
    }
    pub unsafe fn Ziti_enroll_continue(
        _: u32,
        _: c_int,
        _: *mut *mut c_char,
        _: *mut c_ulong,
    ) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_enroll_cancel(_: u32) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_load_context_with_timeout(
        _: *mut ZitiHandle,
        _: *const c_char,
        _: c_int,
    ) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_get_ext_signers(_: ZitiHandle) -> *const *const c_char {
        std::ptr::null()
    }
    pub unsafe fn Ziti_login_external(_: ZitiHandle, _: *const c_char) -> *mut c_char {
        std::ptr::null_mut()
    }
    pub unsafe fn Ziti_login_with_token(_: ZitiHandle, _: *const c_char) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_wait_for_auth(_: ZitiHandle, _: c_int) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_socket(_: c_int) -> ZitiSocket {
        -1
    }
    pub unsafe fn Ziti_connect(
        _: ZitiSocket,
        _: ZitiHandle,
        _: *const c_char,
        _: *const c_char,
    ) -> c_int {
        ZITI_INVALID_STATE
    }
    pub unsafe fn Ziti_close(_: ZitiSocket) -> c_int {
        ZITI_INVALID_STATE
    }
}

/// Whether the SDK is linked into this build. True exactly when the `link-static` feature is on
/// (the ARM app build); host builds and tests link the stubs and read false, which is the normal
/// state of a build that does not route through Ziti.
pub fn available() -> bool {
    cfg!(feature = "link-static")
}

/// Kept for the runtime caller's shape: with a static link there is nothing to load, so this is
/// just [`available`] (`dir` is unused — the archive is in the binary, not a directory).
pub fn ensure_loaded(_dir: Option<&std::path::Path>) -> bool {
    if available() {
        unsafe { ffi::Ziti_lib_init() };
    }
    available()
}

/// Why an SDK call failed: the ZITI_* code and the SDK's own last-error text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZitiError {
    pub code: c_int,
    pub message: String,
}

impl std::fmt::Display for ZitiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ziti error {}: {}", self.code, self.message)
    }
}

/// The load gate every wrapper checks first: the dynlib wrappers panic on an unresolved symbol, so
/// a call on a machine without the deployed libziti must be refused here, as a plain error.
fn gate() -> Result<(), ZitiError> {
    if available() {
        Ok(())
    } else {
        Err(ZitiError {
            code: ZITI_INVALID_STATE,
            message: "libziti is not loaded (no libziti.so in the runtime dir)".into(),
        })
    }
}

fn err(code: c_int) -> ZitiError {
    let p = unsafe { ffi::Ziti_last_error() };
    let message = if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    };
    ZitiError { code, message }
}

fn cstr(s: &str) -> Result<CString, ZitiError> {
    CString::new(s).map_err(|_| ZitiError {
        code: ZITI_INVALID_STATE,
        message: "argument contains a NUL byte".into(),
    })
}

/// Take the identity JSON the SDK allocated (`char **id_json` out-param), or the error. The buffer
/// is freed on the C heap it came from.
unsafe fn take_id_json(
    code: c_int,
    id_json: *mut c_char,
    len: c_ulong,
) -> Result<String, ZitiError> {
    if code != ZITI_OK || id_json.is_null() {
        return Err(err(code));
    }
    let s = unsafe { CStr::from_ptr(id_json) }
        .to_string_lossy()
        .into_owned();
    let _ = len;
    unsafe { libc::free(id_json as *mut c_void) };
    Ok(s)
}

/// Enroll with a one-time enrollment JWT: `Ziti_enroll_identity`. Returns the identity JSON to
/// persist (the config's `identity_file`).
pub fn enroll_jwt(token: &str) -> Result<String, ZitiError> {
    gate()?;
    let token = cstr(token)?;
    let mut id_json: *mut c_char = std::ptr::null_mut();
    let mut len: c_ulong = 0;
    let code = unsafe {
        ffi::Ziti_enroll_identity(
            token.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            &mut id_json,
            &mut len,
        )
    };
    unsafe { take_id_json(code, id_json, len) }
}

/// What an external-authenticator enrollment needs next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalEnroll {
    /// The identity is enrolled; persist the JSON.
    Done(String),
    /// The signer wants an interactive login: open `url` in a browser, then call
    /// [`enroll_continue`] with `pending`.
    LoginRequired { pending: u32, url: String },
}

/// Enroll through an external authenticator (an ext-jwt signer the controller trusts, e.g.
/// authentik): `Ziti_enroll_with_idp` in `ziti_enroll_token` mode, bootstrapped by the network JWT.
pub fn enroll_external(network_jwt: &str, signer: &str) -> Result<ExternalEnroll, ZitiError> {
    gate()?;
    let controller = cstr(network_jwt)?;
    let idp = cstr(signer)?;
    let mut pending: u32 = u32::MAX;
    let mut id_json: *mut c_char = std::ptr::null_mut();
    let mut len: c_ulong = 0;
    let code = unsafe {
        ffi::Ziti_enroll_with_idp(
            controller.as_ptr(),
            ZITI_ENROLL_TOKEN,
            idp.as_ptr(),
            &mut pending,
            &mut id_json,
            &mut len,
        )
    };
    if code == ZITI_EXTERNAL_LOGIN_REQUIRED {
        let url_p = unsafe { ffi::Ziti_enroll_login_url(pending) };
        let url = if url_p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(url_p) }
                .to_string_lossy()
                .into_owned()
        };
        return Ok(ExternalEnroll::LoginRequired { pending, url });
    }
    unsafe { take_id_json(code, id_json, len) }.map(ExternalEnroll::Done)
}

/// Finish a pending interactive enrollment: `Ziti_enroll_continue`.
pub fn enroll_continue(pending: u32, timeout_ms: c_int) -> Result<String, ZitiError> {
    gate()?;
    let mut id_json: *mut c_char = std::ptr::null_mut();
    let mut len: c_ulong = 0;
    let code = unsafe { ffi::Ziti_enroll_continue(pending, timeout_ms, &mut id_json, &mut len) };
    unsafe { take_id_json(code, id_json, len) }
}

/// Abandon a pending interactive enrollment: `Ziti_enroll_cancel`.
pub fn enroll_cancel(pending: u32) {
    if available() {
        unsafe { ffi::Ziti_enroll_cancel(pending) };
    }
}

/// Load an enrolled identity (JSON text, or a path to the identity file) into a context:
/// `Ziti_load_context_with_timeout`. Returns the context handle, or the ZITI_* code —
/// [`ZITI_EXTERNAL_LOGIN_REQUIRED`] means the identity's signer wants a login first
/// ([`ext_signers`], [`login_external`], [`wait_for_auth`]).
pub fn load_context(identity: &str, timeout_ms: c_int) -> Result<ZitiHandle, ZitiError> {
    gate()?;
    let identity = cstr(identity)?;
    let mut h: ZitiHandle = 0;
    let code =
        unsafe { ffi::Ziti_load_context_with_timeout(&mut h, identity.as_ptr(), timeout_ms) };
    if code != ZITI_OK {
        return Err(err(code));
    }
    Ok(h)
}

/// The external signers the controller offers for this context: `Ziti_get_ext_signers`.
pub fn ext_signers(ztx: ZitiHandle) -> Vec<String> {
    if !available() {
        return Vec::new();
    }
    let p = unsafe { ffi::Ziti_get_ext_signers(ztx) };
    let mut out = Vec::new();
    if p.is_null() {
        return out;
    }
    let mut i = 0;
    loop {
        let name = unsafe { *p.add(i) };
        if name.is_null() {
            break;
        }
        out.push(
            unsafe { CStr::from_ptr(name) }
                .to_string_lossy()
                .into_owned(),
        );
        i += 1;
    }
    out
}

/// Start an external login with `signer_name`; returns the URL to open: `Ziti_login_external`.
pub fn login_external(ztx: ZitiHandle, signer_name: &str) -> Result<String, ZitiError> {
    gate()?;
    let signer = cstr(signer_name)?;
    let p = unsafe { ffi::Ziti_login_external(ztx, signer.as_ptr()) };
    if p.is_null() {
        return Err(err(ZITI_INVALID_STATE));
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { libc::free(p as *mut c_void) };
    Ok(s)
}

/// Submit an external JWT the app already holds (e.g. an OIDC token from authentik):
/// `Ziti_login_with_token`.
pub fn login_with_token(ztx: ZitiHandle, token: &str) -> Result<(), ZitiError> {
    gate()?;
    let token = cstr(token)?;
    let code = unsafe { ffi::Ziti_login_with_token(ztx, token.as_ptr()) };
    if code != ZITI_OK {
        return Err(err(code));
    }
    Ok(())
}

/// Block until the context is authenticated (or `timeout_ms` passes, 0 = forever):
/// `Ziti_wait_for_auth`.
pub fn wait_for_auth(ztx: ZitiHandle, timeout_ms: c_int) -> Result<(), ZitiError> {
    gate()?;
    let code = unsafe { ffi::Ziti_wait_for_auth(ztx, timeout_ms) };
    if code != ZITI_OK {
        return Err(err(code));
    }
    Ok(())
}

/// A connected Ziti socket for `service` as a plain file descriptor: `Ziti_socket` +
/// `Ziti_connect`. The caller pumps bytes with ordinary read/write and releases it with
/// [`close_socket`].
pub fn connect(ztx: ZitiHandle, service: &str) -> Result<ZitiSocket, ZitiError> {
    gate()?;
    let service = cstr(service)?;
    let fd = unsafe { ffi::Ziti_socket(SOCK_STREAM) };
    if fd < 0 {
        return Err(err(fd));
    }
    let code = unsafe { ffi::Ziti_connect(fd, ztx, service.as_ptr(), std::ptr::null()) };
    if code != ZITI_OK {
        let e = err(code);
        unsafe { ffi::Ziti_close(fd) };
        return Err(e);
    }
    Ok(fd)
}

/// Release a socket from [`connect`]: `Ziti_close` (a plain `close(2)` also works, but this is the
/// SDK's own cleanup).
pub fn close_socket(fd: ZitiSocket) {
    if available() {
        unsafe { ffi::Ziti_close(fd) };
    } else {
        unsafe { libc::close(fd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // No libziti.so is on the host test's loader path, so the table does not load and every safe
    // path must say so instead of calling an unresolved symbol.
    #[test]
    fn unavailable_without_the_library() {
        assert!(!ensure_loaded(None));
        assert!(!available());
    }

    #[test]
    fn enroll_refused_when_sdk_missing() {
        assert!(!ensure_loaded(None));
        let e = enroll_jwt("eyJhbGciOiJ9.eyJ9.c2ln").unwrap_err();
        assert_ne!(e.code, ZITI_OK);
    }
}

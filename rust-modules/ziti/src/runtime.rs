//! The process-wide Ziti runtime: load the SDK from the install's runtime dir, enroll or reload the
//! identity described by `ziti.json` there, and run one forwarder per service. The configuration
//! file lives in the runtime dir, never in the repository — it carries the enrollment JWT or the
//! identity, both of which are secrets (docs/openziti.md).
//!
//! This is a transport-layer owner (like `plx_net`'s curl gate), not a machine: the worker starts
//! and the file IO happen here, and the layers above only ask [`route`] for a base URL.

use crate::identity::{Enrollment, ZitiConfig};
use crate::sdk::{self, ZitiError};
use crate::tunnel::Tunnel;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The configuration file in the install's runtime dir.
pub const CONFIG_NAME: &str = "ziti.json";
/// The default local port the forwarder listens on when `ziti.json` does not name one.
pub const DEFAULT_PORT: u16 = 18096;

struct Runtime {
    ctx: u32,
    tunnel: Tunnel,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();

fn runtime() -> &'static Mutex<Option<Runtime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

/// Read and validate `ziti.json` from the runtime dir. `None` when the file is absent (the install
/// does not route through Ziti) or unreadable.
pub fn config() -> Option<ZitiConfig> {
    let path = plx_base::paths::in_runtime_dir(CONFIG_NAME);
    let text = std::fs::read_to_string(path).ok()?;
    let cfg: ZitiConfig = serde_json::from_str(&text).ok()?;
    cfg.validate().ok()?;
    Some(cfg)
}

/// The identity JSON for `cfg`: the persisted one when the file exists, else a fresh enrollment
/// with the configured JWT or external signer, persisted for the next start.
fn identity_json(cfg: &ZitiConfig) -> Result<String, ZitiError> {
    if let Ok(text) = std::fs::read_to_string(&cfg.identity_file) {
        if !text.trim().is_empty() {
            return Ok(text);
        }
    }
    let enrolled = match &cfg.enrollment {
        Enrollment::Jwt { token } => sdk::enroll_jwt(token)?,
        Enrollment::ExternalSigner {
            network_jwt,
            signer,
        } => {
            match sdk::enroll_external(network_jwt, signer)? {
                sdk::ExternalEnroll::Done(json) => json,
                // An interactive login cannot complete inside a headless boot: the guide enrolls
                // through the `ziti` CLI (or the signer's token flow) once, which writes the identity
                // file this branch reads.
                sdk::ExternalEnroll::LoginRequired { .. } => {
                    return Err(ZitiError {
                    code: sdk::ZITI_EXTERNAL_LOGIN_REQUIRED,
                    message: "external signer needs an interactive login; enroll once with the ziti CLI".into(),
                });
                }
            }
        }
    };
    if let Some(parent) = cfg.identity_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cfg.identity_file, &enrolled);
    Ok(enrolled)
}

/// The local base URL for `service`, starting the runtime on first use: load libziti, enroll or
/// reload the identity, load the context, start the forwarder. `None` when the install has no
/// `ziti.json`, the SDK is not deployed, or enrollment failed — the caller then uses the server's
/// own address.
pub fn route(service: &str) -> Option<String> {
    let cfg = config()?;
    if cfg.service != service {
        return None;
    }
    if !sdk::ensure_loaded(Some(plx_base::paths::runtime_dir())) {
        return None;
    }
    let mut guard = runtime().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(rt) = guard.as_ref() {
        // The handle is held for the process's life (the SDK context lives until the library
        // shuts down); reading it here keeps the reuse path honest about which context serves.
        plx_base::eventlog::log(&format!("ziti: reusing context {} for {}", rt.ctx, service));
        return Some(rt.tunnel.local_base());
    }
    let identity = identity_json(&cfg).ok()?;
    let ctx = sdk::load_context(&identity, 30_000).ok()?;
    let tunnel = Tunnel::start(ctx, &cfg.service, cfg.local_port).ok()?;
    let base = tunnel.local_base();
    *guard = Some(Runtime { ctx, tunnel });
    Some(base)
}

/// The identity file path the config names, for messages and tests.
pub fn identity_file_of(cfg: &ZitiConfig) -> &PathBuf {
    &cfg.identity_file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Enrollment;
    use std::path::PathBuf;

    #[test]
    fn route_is_none_without_config_or_sdk() {
        // No libziti.so on the host loader path and no ziti.json in a host runtime dir: routing
        // stays off and the caller keeps the server's own address.
        assert!(route("jellyfin").is_none());
    }

    #[test]
    fn config_name_is_ziti_json() {
        let cfg = ZitiConfig {
            identity_file: PathBuf::from("/tmp/x/id.json"),
            service: "jellyfin".to_string(),
            local_port: DEFAULT_PORT,
            enrollment: Enrollment::Jwt {
                token: "eyJhbGciOiJ9.eyJ9.c2ln".to_string(),
            },
        };
        assert_eq!(identity_file_of(&cfg), &PathBuf::from("/tmp/x/id.json"));
        assert_eq!(CONFIG_NAME, "ziti.json");
    }
}

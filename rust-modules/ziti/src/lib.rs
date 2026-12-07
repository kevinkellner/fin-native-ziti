//! plx_ziti: FinNative's OpenZiti layer.
//!
//! The Jellyfin server does not have to be reachable on the open internet: behind an OpenZiti
//! network it is a dial-only service, and this layer reaches it through the OpenZiti C SDK
//! (`libziti`, the `ziti-sdk-c` high-level API in `ziti/zitilib.h`). Like libcurl in `plx_net`,
//! libziti is **bound at run time** by a SONAME candidate list through `plx_base::dynlib!`, so
//! nothing is linked here and a build without the SDK on the machine simply reports
//! [`sdk::available`] as false. `docs/openziti.md` says how to build libziti for the television,
//! enroll an identity (a one-time enrollment JWT, or an external authenticator such as authentik
//! as an ext-jwt signer) and point a saved server at a Ziti service.
//!
//! - [`identity`] is the sans-IO configuration: how to enroll, which service to dial, where the
//!   enrolled identity lives.
//! - [`sdk`] is the runtime-bound SDK table and the safe wrappers over it (enroll, load a context,
//!   dial a service to a plain file descriptor).
//! - [`tunnel`] is the per-service local forwarder: it listens on 127.0.0.1 and pumps bytes
//!   between each accepted local socket and a Ziti connection to the service, so the layers above
//!   keep using their ordinary transports against `http://127.0.0.1:<port>`.

pub mod identity;
pub mod runtime;
pub mod sdk;
pub mod tunnel;

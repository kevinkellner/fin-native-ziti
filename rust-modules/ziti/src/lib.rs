//! plx_ziti: FinNative's OpenZiti layer.
//!
//! The Jellyfin server does not have to be reachable on the open internet: behind an OpenZiti
//! network it is a dial-only service, and this layer reaches it through the OpenZiti C SDK
//! (`libziti`, the `ziti-sdk-c` high-level API in `ziti/zitilib.h`). The SDK is **linked statically
//! into the app** (cargo feature `link-static`; `ci/build-ziti.sh` builds `libziti.a` for webOS and
//! the Makefile links it into the binary), so there is no `dlopen` and no library to deploy. A build
//! without the feature links stub symbols and reports [`sdk::available`] as false.
//! `docs/openziti.md` says how to enroll an identity (a one-time enrollment JWT, or an external
//! authenticator such as authentik as an ext-jwt signer) and point a saved server at a Ziti service.
//!
//! - [`identity`] is the sans-IO configuration: how to enroll, which service to dial, where the
//!   enrolled identity lives.
//! - [`sdk`] is the statically linked SDK surface and the safe wrappers over it (enroll, load a
//!   context, dial a service to a plain file descriptor).
//! - [`tunnel`] is the per-service local forwarder: it listens on 127.0.0.1 and pumps bytes
//!   between each accepted local socket and a Ziti connection to the service, so the layers above
//!   keep using their ordinary transports against `http://127.0.0.1:<port>`.

pub mod identity;
pub mod runtime;
pub mod sdk;
pub mod tunnel;

//! The OpenZiti configuration FinNative keeps for a server: how the identity was enrolled, which
//! service to dial and where to listen locally. Pure data and validation — no IO, no globals — so
//! the sign-in flow and the tests read it the same way.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

/// How the Ziti identity is obtained. The enrolled result is always an identity JSON, which is
/// then persisted (see [`ZitiConfig::identity_file`]) and reloaded on later starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Enrollment {
    /// A one-time enrollment JWT (`ziti edge create identity ... --jwt`, or a JWT issued by an
    /// external authenticator configured on the controller as an ext-jwt signer): the SDK trades
    /// it for a full identity via `Ziti_enroll_identity`.
    Jwt { token: String },
    /// An external authenticator (e.g. authentik) that the controller trusts as an ext-jwt
    /// signer: the SDK bootstraps from the network JWT and runs the signer's login flow via
    /// `Ziti_enroll_with_idp`. `signer` is the ext-jwt signer's name on the controller.
    ExternalSigner { network_jwt: String, signer: String },
}

impl Enrollment {
    /// A JWT is three base64url parts and starts with `eyJ`; the SDK's own doc says a token's parts
    /// start with "eyJ". Anything else is refused before it reaches the network.
    pub fn validate(&self) -> Result<(), ConfigError> {
        match self {
            Enrollment::Jwt { token } => validate_jwt(token, "token"),
            Enrollment::ExternalSigner {
                network_jwt,
                signer,
            } => {
                validate_jwt(network_jwt, "network_jwt")?;
                if signer.trim().is_empty() {
                    return Err(ConfigError::EmptySigner);
                }
                Ok(())
            }
        }
    }
}

fn validate_jwt(jwt: &str, field: &str) -> Result<(), ConfigError> {
    let jwt = jwt.trim();
    let parts = jwt.split('.').count();
    if parts == 3 && jwt.starts_with("eyJ") {
        Ok(())
    } else {
        Err(ConfigError::MalformedJwt(field.to_string()))
    }
}

/// One saved server's OpenZiti settings: the identity to enroll or reload, the service to dial and
/// the local port the forwarder listens on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZitiConfig {
    /// Where the enrolled identity JSON lives once enrollment has run.
    pub identity_file: PathBuf,
    /// The service the Jellyfin server is bound to (`ziti edge create service` + a bind/forward).
    pub service: String,
    /// The local port the forwarder listens on; the client's base URL becomes
    /// `http://127.0.0.1:<local_port>`. 0 asks for an ephemeral port.
    pub local_port: u16,
    /// How to obtain the identity when `identity_file` does not hold one yet.
    pub enrollment: Enrollment,
}

/// Why a [`ZitiConfig`] was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The service name is empty or whitespace.
    EmptyService,
    /// The identity file path is empty.
    EmptyIdentityFile,
    /// A JWT field did not look like a JWT (three base64url parts starting with `eyJ`).
    MalformedJwt(String),
    /// An external-signer enrollment named no signer.
    EmptySigner,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::EmptyService => write!(f, "the Ziti service name is empty"),
            ConfigError::EmptyIdentityFile => write!(f, "the identity file path is empty"),
            ConfigError::MalformedJwt(field) => write!(
                f,
                "{field} is not a JWT (expected three parts starting with eyJ)"
            ),
            ConfigError::EmptySigner => write!(f, "the external signer name is empty"),
        }
    }
}

impl ZitiConfig {
    /// The whole config, or why it is refused. An enrollment's JWT is validated too.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.service.trim().is_empty() {
            return Err(ConfigError::EmptyService);
        }
        if self.identity_file.as_os_str().is_empty() {
            return Err(ConfigError::EmptyIdentityFile);
        }
        self.enrollment.validate()
    }

    /// The base URL the client uses while the forwarder for `service` is up.
    pub fn local_base(&self, bound_port: u16) -> String {
        format!("http://127.0.0.1:{bound_port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt() -> String {
        "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ4In0.c2ln".to_string()
    }

    fn config() -> ZitiConfig {
        ZitiConfig {
            identity_file: PathBuf::from("/tmp/finnative/ziti-identity.json"),
            service: "jellyfin".to_string(),
            local_port: 18096,
            enrollment: Enrollment::Jwt { token: jwt() },
        }
    }

    #[test]
    fn valid_config_passes() {
        assert!(config().validate().is_ok());
    }

    #[test]
    fn empty_service_refused() {
        let mut c = config();
        c.service = "  ".to_string();
        assert_eq!(c.validate(), Err(ConfigError::EmptyService));
    }

    #[test]
    fn malformed_jwt_refused() {
        let mut c = config();
        c.enrollment = Enrollment::Jwt {
            token: "not-a-jwt".to_string(),
        };
        assert_eq!(
            c.validate(),
            Err(ConfigError::MalformedJwt("token".to_string()))
        );
        // Two parts only is not a JWT either.
        c.enrollment = Enrollment::Jwt {
            token: "eyJhbGciOiJ9.c2ln".to_string(),
        };
        assert!(c.validate().is_err());
    }

    #[test]
    fn external_signer_needs_jwt_and_name() {
        let mut c = config();
        c.enrollment = Enrollment::ExternalSigner {
            network_jwt: jwt(),
            signer: "authentik".to_string(),
        };
        assert!(c.validate().is_ok());
        c.enrollment = Enrollment::ExternalSigner {
            network_jwt: jwt(),
            signer: " ".to_string(),
        };
        assert_eq!(c.validate(), Err(ConfigError::EmptySigner));
        c.enrollment = Enrollment::ExternalSigner {
            network_jwt: "bad".to_string(),
            signer: "authentik".to_string(),
        };
        assert_eq!(
            c.validate(),
            Err(ConfigError::MalformedJwt("network_jwt".to_string()))
        );
    }

    #[test]
    fn local_base_names_the_bound_port() {
        assert_eq!(config().local_base(18096), "http://127.0.0.1:18096");
    }

    #[test]
    fn config_round_trips_through_json() {
        let c = config();
        let s = serde_json::to_string(&c).unwrap();
        let back: ZitiConfig = serde_json::from_str(&s).unwrap();
        assert_eq!(c, back);
    }
}

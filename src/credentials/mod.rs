//! Credential resolution separated from inventory and SSH transport.
//! No provider may include raw secret values or upstream error bodies in errors.
mod environment;
mod vault;
mod native_vault;

pub use environment::EnvironmentCredentialProvider;
pub use native_vault::{VaultrsBackend, VaultConfigError};
pub use vault::{VaultCredentialProvider, VaultKv2Backend, VaultKv2Secret, VaultReadError, VaultReadFuture};
use crate::inventory::CredentialRef;
use std::{fmt, future::Future, path::PathBuf, pin::Pin};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthenticationKind {
    PrivateKey,
    Password,
}

pub(crate) enum SshAuthentication {
    PrivateKey(PathBuf),
    Password(Zeroizing<String>),
}

impl SshAuthentication {
    pub(crate) fn kind(&self) -> AuthenticationKind {
        match self {
            Self::PrivateKey(_) => AuthenticationKind::PrivateKey,
            Self::Password(_) => AuthenticationKind::Password,
        }
    }

    pub(crate) fn to_router_auth(&self) -> router_connect_rs::AuthMethod {
        match self {
            Self::PrivateKey(path) => router_connect_rs::AuthMethod::PrivateKey {
                path: path.clone(), passphrase: None,
            },
            // The current router-connect-rs API consumes an owned String.
            // That transport-owned copy is outside our zeroization guarantee.
            Self::Password(password) => router_connect_rs::AuthMethod::Password(password.as_str().to_owned()),
        }
    }
}

/// Resolved credentials; deliberately not Clone, Serialize or Display.
pub struct Credentials {
    username: String,
    authentication: SshAuthentication,
}

impl Credentials {
    pub fn private_key(username: String, path: PathBuf) -> Result<Self, CredentialError> {
        Self::new(username, SshAuthentication::PrivateKey(path))
    }

    pub fn password(username: String, password: String) -> Result<Self, CredentialError> {
        Self::new(username, SshAuthentication::Password(Zeroizing::new(password)))
    }

    fn new(username: String, authentication: SshAuthentication) -> Result<Self, CredentialError> {
        if username.is_empty() || username.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(CredentialError::InvalidCredential);
        }
        let valid = match &authentication {
            SshAuthentication::PrivateKey(path) => !path.as_os_str().is_empty(),
            SshAuthentication::Password(password) => !password.is_empty(),
        };
        if !valid { return Err(CredentialError::InvalidCredential); }
        Ok(Self { username, authentication })
    }

    pub fn authentication_kind(&self) -> AuthenticationKind { self.authentication.kind() }

    pub(crate) fn into_parts(self) -> (String, SshAuthentication) {
        (self.username, self.authentication)
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("authentication", &self.authentication_kind())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialError {
    WrongProvider,
    ProviderUnavailable,
    MissingCredential,
    InvalidCredential,
    AccessDenied,
    NotFound,
    BackendUnavailable,
    InvalidResponse,
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongProvider => "credential reference has the wrong provider",
            Self::ProviderUnavailable => "credential provider is not configured",
            Self::MissingCredential => "required credential is missing",
            Self::InvalidCredential => "invalid credential or credential reference",
            Self::AccessDenied => "credential access denied",
            Self::NotFound => "credential not found",
            Self::BackendUnavailable => "credential backend unavailable",
            Self::InvalidResponse => "invalid credential backend response",
        })
    }
}
impl std::error::Error for CredentialError {}

pub type CredentialFuture<'a> = Pin<Box<dyn Future<Output = Result<Credentials, CredentialError>> + Send + 'a>>;

/// Object-safe async interface. Implementations resolve a typed reference,
/// not device configuration; no implicit fallback or persistent secret cache.
pub trait CredentialProvider: Send + Sync {
    fn resolve<'a>(&'a self, reference: &'a CredentialRef) -> CredentialFuture<'a>;
}

pub struct CredentialProviders<'a> {
    environment: &'a dyn CredentialProvider,
    vault: Option<&'a dyn CredentialProvider>,
}

impl<'a> CredentialProviders<'a> {
    pub fn new(environment: &'a dyn CredentialProvider, vault: Option<&'a dyn CredentialProvider>) -> Self {
        Self { environment, vault }
    }
}

impl CredentialProvider for CredentialProviders<'_> {
    fn resolve<'a>(&'a self, reference: &'a CredentialRef) -> CredentialFuture<'a> {
        match reference {
            CredentialRef::Environment { .. } | CredentialRef::EnvironmentPassword { .. } =>
                self.environment.resolve(reference),
            CredentialRef::Vault { .. } => match self.vault {
                Some(provider) => provider.resolve(reference),
                None => Box::pin(async { Err(CredentialError::ProviderUnavailable) }),
            },
        }
    }
}

#[cfg(test)]
mod tests;

//! Vault KV v2 provider logic, independent of the client transport.
//! The real vaultrs backend will implement VaultKv2Backend. This milestone
//! only supplies the injectable contract, not a live Vault HTTP client.
use super::{CredentialError, CredentialFuture, CredentialProvider, Credentials};
use crate::inventory::CredentialRef;
use std::{future::Future, pin::Pin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultReadError {
    AccessDenied,
    NotFound,
    Unavailable,
    InvalidResponse,
}

impl From<VaultReadError> for CredentialError {
    fn from(error: VaultReadError) -> Self {
        match error {
            VaultReadError::AccessDenied => Self::AccessDenied,
            VaultReadError::NotFound => Self::NotFound,
            VaultReadError::Unavailable => Self::BackendUnavailable,
            VaultReadError::InvalidResponse => Self::InvalidResponse,
        }
    }
}

/// A typed KV v2 payload with a username and password. Debug is redacted by
/// Credentials. The backend must never log response bodies or tokens.
#[derive(Debug)]
pub struct VaultKv2Secret(Credentials);

impl VaultKv2Secret {
    pub fn new(username: String, password: String) -> Result<Self, VaultReadError> {
        Credentials::password(username, password).map(Self).map_err(|_| VaultReadError::InvalidResponse)
    }
}

pub type VaultReadFuture<'a> = Pin<Box<dyn Future<Output = Result<VaultKv2Secret, VaultReadError>> + Send + 'a>>;

/// Only KV v2 logical mount and secret path, not URLs or /data/ paths.
/// The concrete backend owns client configuration, token and TLS handling.
pub trait VaultKv2Backend: Send + Sync {
    fn read<'a>(&'a self, mount: &'a str, path: &'a str) -> VaultReadFuture<'a>;
}

pub struct VaultCredentialProvider<B> {
    backend: B,
}

impl<B> VaultCredentialProvider<B> {
    pub fn new(backend: B) -> Self { Self { backend } }
}

fn valid_path(path: &str) -> bool {
    path.split('/').all(|segment| {
        !segment.is_empty() && segment.len() <= 128 && !matches!(segment, "." | "..")
            && segment.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

impl<B: VaultKv2Backend> CredentialProvider for VaultCredentialProvider<B> {
    fn resolve<'a>(&'a self, reference: &'a CredentialRef) -> CredentialFuture<'a> {
        Box::pin(async move {
            let CredentialRef::Vault { mount, path } = reference else {
                return Err(CredentialError::WrongProvider);
            };
            if !valid_path(mount) || !valid_path(path) {
                return Err(CredentialError::InvalidCredential);
            }
            let secret = self.backend.read(mount, path).await?;
            Ok(secret.0)
        })
    }
}

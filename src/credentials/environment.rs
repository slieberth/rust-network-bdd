use super::{CredentialError, CredentialFuture, CredentialProvider, Credentials};
use crate::inventory::CredentialRef;
use std::{ffi::OsString, path::PathBuf};

/// Resolves only the variable names explicitly referenced by an inventory host.
/// No key file is opened here. Environment is read at resolution time.
#[derive(Default)]
pub struct EnvironmentCredentialProvider;

fn valid_env(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl EnvironmentCredentialProvider {
    pub(crate) fn resolve_with(
        reference: &CredentialRef,
        mut read: impl FnMut(&str) -> Option<OsString>,
    ) -> Result<Credentials, CredentialError> {
        match reference {
            CredentialRef::Environment { username_env, key_env } => {
                if !valid_env(username_env) || !valid_env(key_env) {
                    return Err(CredentialError::InvalidCredential);
                }
                let username = read(username_env).ok_or(CredentialError::MissingCredential)?
                    .into_string().map_err(|_| CredentialError::InvalidCredential)?;
                let key = read(key_env).ok_or(CredentialError::MissingCredential)?;
                Credentials::private_key(username, PathBuf::from(key))
            }
            CredentialRef::EnvironmentPassword { username_env, password_env } => {
                if !valid_env(username_env) || !valid_env(password_env) || username_env == password_env {
                    return Err(CredentialError::InvalidCredential);
                }
                let username = read(username_env).ok_or(CredentialError::MissingCredential)?
                    .into_string().map_err(|_| CredentialError::InvalidCredential)?;
                let password = read(password_env).ok_or(CredentialError::MissingCredential)?
                    .into_string().map_err(|_| CredentialError::InvalidCredential)?;
                Credentials::password(username, password)
            }
            _ => Err(CredentialError::WrongProvider),
        }
    }
}

impl CredentialProvider for EnvironmentCredentialProvider {
    fn resolve<'a>(&'a self, reference: &'a CredentialRef) -> CredentialFuture<'a> {
        Box::pin(async move { Self::resolve_with(reference, |name| std::env::var_os(name)) })
    }
}

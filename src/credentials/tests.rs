use super::*;
use std::{ffi::OsString, path::PathBuf, sync::Mutex};

fn env_ref() -> CredentialRef {
    CredentialRef::Environment { username_env: "LAB_USER".into(), key_env: "LAB_KEY".into() }
}
fn vault_ref() -> CredentialRef {
    CredentialRef::Vault { mount: "secret".into(), path: "network/zebra-rs".into() }
}

#[test]
fn environment_reads_only_named_variables_without_opening_key() {
    let mut reads = Vec::new();
    let credentials = EnvironmentCredentialProvider::resolve_with(&env_ref(), |name| {
        reads.push(name.to_owned());
        match name {
            "LAB_USER" => Some(OsString::from("fixture-user")),
            "LAB_KEY" => Some(OsString::from("/nonexistent/fixture-key")),
            _ => panic!("unexpected variable lookup"),
        }
    }).unwrap();
    assert_eq!(reads, ["LAB_USER".to_owned(), "LAB_KEY".to_owned()]);
    assert_eq!(credentials.authentication_kind(), AuthenticationKind::PrivateKey);
    let (username, auth) = credentials.into_parts();
    assert_eq!(username, "fixture-user");
    assert!(matches!(auth, SshAuthentication::PrivateKey(path) if path == PathBuf::from("/nonexistent/fixture-key")));
}

#[test]
fn environment_missing_and_invalid_values_fail_closed() {
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&env_ref(), |_| None).unwrap_err(), CredentialError::MissingCredential);
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&env_ref(), |_| Some("".into())).unwrap_err(), CredentialError::InvalidCredential);
    let invalid = CredentialRef::Environment { username_env: "BAD=KEY".into(), key_env: "LAB_KEY".into() };
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&invalid, |_| panic!("invalid name must not be read")).unwrap_err(), CredentialError::InvalidCredential);
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&vault_ref(), |_| panic!("wrong provider must not read environment")).unwrap_err(), CredentialError::WrongProvider);
}

#[test]
fn credentials_debug_and_errors_redact_values() {
    let credentials = Credentials::password("fixture-user".into(), "fixture-secret".into()).unwrap();
    assert_eq!(credentials.authentication_kind(), AuthenticationKind::Password);
    let debug = format!("{credentials:?}");
    assert!(!debug.contains("fixture-secret") && !debug.contains("fixture-user"));
    let bad = Credentials::password("user\nfixture-secret".into(), "secret".into()).unwrap_err();
    assert!(!format!("{bad:?} {bad}").contains("fixture-secret"));
    assert_eq!(Credentials::password("user".into(), "".into()).unwrap_err(), CredentialError::InvalidCredential);
}

struct MockVault {
    calls: Mutex<Vec<(String, String)>>,
    error: Option<VaultReadError>,
}
impl MockVault {
    fn new(error: Option<VaultReadError>) -> Self { Self { calls: Mutex::new(Vec::new()), error } }
}
impl VaultKv2Backend for MockVault {
    fn read<'a>(&'a self, mount: &'a str, path: &'a str) -> VaultReadFuture<'a> {
        Box::pin(async move {
            self.calls.lock().unwrap().push((mount.to_owned(), path.to_owned()));
            if let Some(error) = self.error { return Err(error); }
            VaultKv2Secret::new("mock-vault-user".into(), "mock-vault-password".into())
        })
    }
}

/// A mock can be borrowed and inspected without shared mutable global state.
struct BorrowedVault<'a>(&'a MockVault);
impl VaultKv2Backend for BorrowedVault<'_> {
    fn read<'a>(&'a self, mount: &'a str, path: &'a str) -> VaultReadFuture<'a> {
        self.0.read(mount, path)
    }
}

#[tokio::test]
async fn vault_provider_uses_exact_kv2_logical_mount_and_path() {
    let backend = MockVault::new(None);
    let provider = VaultCredentialProvider::new(BorrowedVault(&backend));
    let credentials = provider.resolve(&vault_ref()).await.unwrap();
    assert_eq!(*backend.calls.lock().unwrap(), vec![("secret".to_owned(), "network/zebra-rs".to_owned())]);
    assert_eq!(credentials.authentication_kind(), AuthenticationKind::Password);
    let (username, auth) = credentials.into_parts();
    assert_eq!(username, "mock-vault-user");
    assert!(matches!(auth, SshAuthentication::Password(password) if password.as_str() == "mock-vault-password"));
}

#[tokio::test]
async fn vault_provider_rejects_wrong_provider_and_invalid_path_before_read() {
    let backend = MockVault::new(None);
    let provider = VaultCredentialProvider::new(BorrowedVault(&backend));
    assert_eq!(provider.resolve(&env_ref()).await.unwrap_err(), CredentialError::WrongProvider);
    for path in ["../bad", "network//bad", "https://example.org", "network/a?version=1"] {
        let reference = CredentialRef::Vault { mount: "secret".into(), path: path.into() };
        assert_eq!(provider.resolve(&reference).await.unwrap_err(), CredentialError::InvalidCredential);
    }
    assert!(backend.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn vault_backend_errors_map_to_sanitized_categories() {
    for (backend_error, expected) in [
        (VaultReadError::AccessDenied, CredentialError::AccessDenied),
        (VaultReadError::NotFound, CredentialError::NotFound),
        (VaultReadError::Unavailable, CredentialError::BackendUnavailable),
        (VaultReadError::InvalidResponse, CredentialError::InvalidResponse),
    ] {
        let provider = VaultCredentialProvider::new(MockVault::new(Some(backend_error)));
        assert_eq!(provider.resolve(&vault_ref()).await.unwrap_err(), expected);
    }
    assert!(matches!(VaultKv2Secret::new("user".into(), "".into()), Err(VaultReadError::InvalidResponse)));
}

struct NoRead;
impl CredentialProvider for NoRead {
    fn resolve<'a>(&'a self, _: &'a CredentialRef) -> CredentialFuture<'a> {
        panic!("unexpected fallback")
    }
}

#[tokio::test]
async fn routing_selects_only_requested_provider_and_never_falls_back() {
    let vault = VaultCredentialProvider::new(MockVault::new(None));
    let providers = CredentialProviders::new(&NoRead, Some(&vault));
    assert_eq!(providers.resolve(&vault_ref()).await.unwrap().authentication_kind(), AuthenticationKind::Password);
    let unavailable = CredentialProviders::new(&NoRead, None);
    assert_eq!(unavailable.resolve(&vault_ref()).await.unwrap_err(), CredentialError::ProviderUnavailable);
    let denied = VaultCredentialProvider::new(MockVault::new(Some(VaultReadError::AccessDenied)));
    let providers = CredentialProviders::new(&NoRead, Some(&denied));
    assert_eq!(providers.resolve(&vault_ref()).await.unwrap_err(), CredentialError::AccessDenied);
}

#[test]
fn environment_password_uses_only_named_variables_and_rejects_missing_values() {
    let reference = CredentialRef::EnvironmentPassword {
        username_env: "IOS_USER".into(), password_env: "IOS_PASSWORD".into(),
    };
    let mut reads = Vec::new();
    let credentials = EnvironmentCredentialProvider::resolve_with(&reference, |name| {
        reads.push(name.to_owned());
        match name {
            "IOS_USER" => Some("fixture-user".into()),
            "IOS_PASSWORD" => Some("fixture-password".into()),
            _ => panic!("unexpected variable lookup"),
        }
    }).unwrap();
    assert_eq!(reads, ["IOS_USER".to_owned(), "IOS_PASSWORD".to_owned()]);
    assert_eq!(credentials.authentication_kind(), AuthenticationKind::Password);
    assert!(!format!("{credentials:?}").contains("fixture-password"));
    let (_, auth) = credentials.into_parts();
    assert!(matches!(auth, SshAuthentication::Password(secret) if secret.as_str() == "fixture-password"));
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&reference, |name| {
        (name == "IOS_USER").then(|| "fixture-user".into())
    }).unwrap_err(), CredentialError::MissingCredential);
    assert_eq!(EnvironmentCredentialProvider::resolve_with(&reference, |name| {
        Some(if name == "IOS_USER" { "fixture-user" } else { "" }.into())
    }).unwrap_err(), CredentialError::InvalidCredential);
}

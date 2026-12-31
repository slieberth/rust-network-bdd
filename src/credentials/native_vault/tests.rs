use super::*;
use crate::{credentials::{AuthenticationKind, CredentialProvider, VaultCredentialProvider}, inventory::CredentialRef};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, task::JoinHandle, time::timeout};

fn config(address: &str, allow_http: bool) -> Result<VaultConfig, VaultConfigError> {
    VaultConfig::from_lookup(|k| match k {
        "VAULT_ADDR" => Some(address.to_owned()),
        "VAULT_TOKEN" => Some("fixture-token".to_owned()),
        "BDD_VAULT_ALLOW_HTTP_LOOPBACK" if allow_http => Some("1".to_owned()),
        _ => None,
    })
}

#[test]
fn config_requires_origin_and_secure_transport() {
    assert!(config("https://vault.example:8200", false).is_ok());
    assert!(config("http://127.0.0.1:8200", true).is_ok());
    assert!(config("http://[::1]:8200", true).is_ok());
    for address in ["http://127.0.0.1:8200", "http://vault.example:8200", "http://localhost:8200"] {
        assert_eq!(config(address, false).err().unwrap(), VaultConfigError::InsecureTransport);
    }
    assert_eq!(config("http://vault.example:8200", true).err().unwrap(), VaultConfigError::InsecureTransport);
    for address in ["not-a-url", "https://user:pass@vault.example", "https://vault.example/v1",
        "https://vault.example?secret=foo", "https://vault.example/#x", "ftp://vault.example/"] {
        assert_eq!(config(address, true).err().unwrap(), VaultConfigError::InvalidAddress);
    }
}

#[test]
fn missing_and_invalid_token_fail_without_disclosing_secret() {
    assert_eq!(VaultConfig::from_lookup(|_| None).err().unwrap(), VaultConfigError::MissingAddress);
    let no_token = VaultConfig::from_lookup(|k| (k == "VAULT_ADDR").then(|| "https://vault.example".into()));
    assert_eq!(no_token.err().unwrap(), VaultConfigError::MissingToken);
    let invalid = VaultConfig::from_lookup(|k| match k {
        "VAULT_ADDR" => Some("https://vault.example".into()),
        "VAULT_TOKEN" => Some("fixture\nsecret".into()),
        _ => None,
    }).err().unwrap();
    assert_eq!(invalid, VaultConfigError::InvalidToken);
    assert!(!format!("{invalid:?} {invalid}").contains("fixture"));
}

#[test]
fn ca_path_errors_are_sanitized() {
    let c = VaultConfig::from_lookup(|k| match k {
        "VAULT_ADDR" => Some("https://vault.example".into()),
        "VAULT_TOKEN" => Some("fixture-token".into()),
        "VAULT_CACERT" => Some("/nonexistent-path-for-test/ca.pem".into()),
        _ => None,
    }).unwrap();
    let err = VaultrsBackend::new(c).err().unwrap();
    assert_eq!(err, VaultConfigError::InvalidCa);
    assert!(!err.to_string().contains("nonexistent"));
}

fn response(body: &str, status: &str, headers: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}", body.len())
}

async fn mock_server(rep: String) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut stream, _) = timeout(Duration::from_secs(5), listener.accept()).await.unwrap().unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0; 1024];
        while !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
            let count = timeout(Duration::from_secs(5), stream.read(&mut buf)).await.unwrap().unwrap();
            assert!(count > 0 && bytes.len() < 16384);
            bytes.extend_from_slice(&buf[..count]);
        }
        stream.write_all(rep.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
        String::from_utf8(bytes).unwrap()
    });
    (url, task)
}

fn kv_response(data: &str) -> String {
    format!(r#"{{"request_id":"fixture","lease_id":"","renewable":false,"lease_duration":0,"data":{{"data":{data},"metadata":{{"created_time":"2026-01-01T00:00:00Z","custom_metadata":null,"deletion_time":"","destroyed":false,"version":1}}}},"wrap_info":null,"warnings":null,"auth":null}}"#)
}

fn reference() -> CredentialRef {
    CredentialRef::Vault { mount: "secret".into(), path: "network/zebra-rs".into() }
}

#[tokio::test]
async fn native_read_uses_kv2_endpoint_and_token_and_resolves_credentials() {
    let body = kv_response(r#"{"username":"fixture-user","password":"fixture-password"}"#);
    let (url, server) = mock_server(response(&body, "200 OK", "")).await;
    let backend = VaultrsBackend::new(config(&url, true).unwrap()).unwrap();
    let provider = VaultCredentialProvider::new(backend);
    let resolved = provider.resolve(&reference()).await.unwrap();
    assert_eq!(resolved.authentication_kind(), AuthenticationKind::Password);
    let (username, auth) = resolved.into_parts();
    assert_eq!(username, "fixture-user");
    assert!(matches!(auth, super::super::SshAuthentication::Password(p) if p.as_str() == "fixture-password"));
    let request = server.await.unwrap();
    // Rustify can append an empty query when no secret version is selected.
    let mut line = request.lines().next().unwrap().split_whitespace();
    assert_eq!(line.next(), Some("GET"));
    let target = line.next().unwrap();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    assert_eq!(path, "/v1/secret/data/network/zebra-rs", "unexpected fixture request target: {target}");
    assert!(query.is_empty(), "expected latest secret version");
    assert_eq!(line.next(), Some("HTTP/1.1"));
    assert!(request.to_ascii_lowercase().contains("\r\nx-vault-token: fixture-token\r\n"));
}

#[tokio::test]
async fn native_read_maps_denied_missing_and_invalid_payload() {
    for (status, body, expected) in [
        ("403 Forbidden", r#"{"errors":["fixture-sensitive-error"]}"#.to_owned(), VaultReadError::AccessDenied),
        ("404 Not Found", r#"{"errors":[]}"#.to_owned(), VaultReadError::NotFound),
        ("200 OK", kv_response(r#"{"username":"fixture-user"}"#), VaultReadError::InvalidResponse),
    ] {
        let (url, server) = mock_server(response(&body, status, "")).await;
        let backend = VaultrsBackend::new(config(&url, true).unwrap()).unwrap();
        let err = backend.read("secret", "network/zebra-rs").await.unwrap_err();
        assert_eq!(err, expected);
        assert!(!format!("{err:?}").contains("fixture-sensitive-error"));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn native_read_does_not_follow_redirects() {
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!("Location: http://{}/token-sink\r\n", target.local_addr().unwrap());
    let (url, server) = mock_server(response(r#"{"errors":["redirect"]}"#, "307 Temporary Redirect", &location)).await;
    let backend = VaultrsBackend::new(config(&url, true).unwrap()).unwrap();
    assert!(backend.read("secret", "network/zebra-rs").await.is_err());
    server.await.unwrap();
    assert!(timeout(Duration::from_millis(250), target.accept()).await.is_err());
}

#[tokio::test]
#[ignore = "requires explicitly configured authorized Vault KV v2 lab"]
async fn live_kv2_credentials() {
    let mount = std::env::var("BDD_VAULT_MOUNT").expect("BDD_VAULT_MOUNT is required");
    let path = std::env::var("BDD_VAULT_PATH").expect("BDD_VAULT_PATH is required");
    let backend = VaultrsBackend::from_env().expect("Invalid Vault client configuration");
    let provider = VaultCredentialProvider::new(backend);
    let credentials = provider.resolve(&CredentialRef::Vault { mount, path }).await
        .expect("Vault KV v2 read failed");
    assert_eq!(credentials.authentication_kind(), AuthenticationKind::Password);
    // Do not display username, password, token, or response payload.
}

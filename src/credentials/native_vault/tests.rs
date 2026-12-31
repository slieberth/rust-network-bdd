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

fn approle_config(address: &str) -> VaultConfig {
    VaultConfig::from_lookup(|k| match k {
        "VAULT_ADDR" => Some(address.into()),
        "BDD_VAULT_ALLOW_HTTP_LOOPBACK" => Some("1".into()),
        "BDD_VAULT_AUTH_METHOD" => Some("approle".into()),
        "BDD_VAULT_APPROLE_MOUNT" => Some("bdd-auth".into()),
        "VAULT_ROLE_ID" => Some("fixture-role-id".into()),
        "VAULT_SECRET_ID" => Some("fixture-secret-id".into()),
        "VAULT_NAMESPACE" => Some("fixture-namespace".into()),
        "VAULT_TOKEN" => panic!("AppRole must never read the static token"),
        _ => None,
    }).unwrap()
}

#[test]
fn approle_config_requires_explicit_mode_and_both_ids() {
    fn check(mode: &str, role: Option<&str>, secret: Option<&str>, mount: Option<&str>) -> Result<VaultConfig, VaultConfigError> {
        VaultConfig::from_lookup(|k| match k {
            "VAULT_ADDR" => Some("https://vault.example".into()),
            "BDD_VAULT_AUTH_METHOD" => Some(mode.into()),
            "VAULT_ROLE_ID" => role.map(str::to_owned),
            "VAULT_SECRET_ID" => secret.map(str::to_owned),
            "BDD_VAULT_APPROLE_MOUNT" => mount.map(str::to_owned),
            "VAULT_TOKEN" => panic!("unexpected token lookup"),
            _ => None,
        })
    }
    assert_eq!(check("unknown", None, None, None).err(), Some(VaultConfigError::InvalidAuthMethod));
    assert_eq!(check("approle", None, Some("secret"), None).err(), Some(VaultConfigError::MissingRoleId));
    assert_eq!(check("approle", Some("role"), None, None).err(), Some(VaultConfigError::MissingSecretId));
    assert_eq!(check("approle", Some("role"), Some("fixture\nsecret"), None).err(), Some(VaultConfigError::InvalidAppRoleCredential));
    assert_eq!(check("approle", Some("role"), Some("secret"), Some("../bad")).err(), Some(VaultConfigError::InvalidAppRoleMount));
    let config = check("approle", Some("role"), Some("secret"), None).unwrap();
    assert!(matches!(config.auth, VaultAuth::AppRole(a) if a.mount == "approle"));
    let token = VaultConfig::from_lookup(|k| match k {
        "VAULT_ADDR" => Some("https://vault.example".into()),
        "VAULT_TOKEN" => Some("fixture-token".into()),
        "VAULT_ROLE_ID" | "VAULT_SECRET_ID" => panic!("token mode must not read AppRole IDs"),
        _ => None,
    }).unwrap();
    assert!(matches!(token.auth, VaultAuth::Token(_)));
}

async fn mock_exchange(responses: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for rep in responses {
            let (mut stream, _) = timeout(Duration::from_secs(5), listener.accept()).await.unwrap().unwrap();
            let mut bytes = Vec::new();
            let mut buf = [0; 1024];
            loop {
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = std::str::from_utf8(&bytes[..end]).unwrap();
                    let len = headers.lines().filter_map(|line| line.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .map(|(_, v)| v.trim().parse::<usize>().unwrap()).unwrap_or(0);
                    if bytes.len() >= end + 4 + len { break; }
                }
                let count = timeout(Duration::from_secs(5), stream.read(&mut buf)).await.unwrap().unwrap();
                assert!(count > 0 && bytes.len() < 16384);
                bytes.extend_from_slice(&buf[..count]);
            }
            requests.push(String::from_utf8(bytes).unwrap());
            stream.write_all(rep.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
        }
        // There must not be a fallback or unexpected next request.
        assert!(timeout(Duration::from_millis(250), listener.accept()).await.is_err());
        requests
    });
    (url, task)
}

fn auth_response(token: &str, ttl: u64) -> String {
    serde_json::json!({
        "request_id": "fixture",
        "lease_id": "",
        "renewable": false,
        "lease_duration": 0,
        "data": null,
        "warnings": null,
        "wrap_info": null,
        "auth": {
            "client_token": token, "accessor": "fixture-accessor",
            "policies": ["bdd-read"], "token_policies": ["bdd-read"],
            "metadata": null, "lease_duration": ttl, "renewable": false,
            "entity_id": "fixture", "token_type": "service", "orphan": true
        }
    }).to_string()
}

#[tokio::test]
async fn approle_login_then_kv_read_uses_issued_token_and_clears_it() {
    let kv = kv_response(r#"{"username":"fixture-user","password":"fixture-password"}"#);
    let (url, server) = mock_exchange(vec![
        response(&auth_response("fixture-issued-first", 60), "200 OK", ""),
        response(&kv, "200 OK", ""),
        response(&auth_response("fixture-issued-second", 60), "200 OK", ""),
        response(&kv, "200 OK", ""),
    ]).await;
    let backend = VaultrsBackend::new(approle_config(&url)).unwrap();
    for _ in 0..2 {
        assert!(backend.read("secret", "network/zebra-rs").await.is_ok());
        let client = backend.client.lock().await;
        assert!(client.middle.token.is_empty() && client.settings.token.is_empty());
    }
    let requests = server.await.unwrap();
    for (login, read, issued) in [(&requests[0], &requests[1], "fixture-issued-first"),
                                   (&requests[2], &requests[3], "fixture-issued-second")] {
        assert!(login.starts_with("POST /v1/auth/bdd-auth/login"));
        let (headers, body) = login.split_once("\r\n\r\n").unwrap();
        assert!(!headers.to_ascii_lowercase().contains("x-vault-token:"));
        assert!(headers.to_ascii_lowercase().contains("x-vault-namespace: fixture-namespace"));
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["role_id"], "fixture-role-id");
        assert_eq!(body["secret_id"], "fixture-secret-id");
        assert!(read.starts_with("GET /v1/secret/data/network/zebra-rs"));
        assert!(read.to_ascii_lowercase().contains(&format!("\r\nx-vault-token: {issued}\r\n")));
        assert!(read.to_ascii_lowercase().contains("x-vault-namespace: fixture-namespace"));
        assert!(!read.contains("fixture-secret-id"));
    }
}

#[tokio::test]
async fn approle_denied_or_invalid_login_never_reads_kv() {
    for (status, body, expected) in [
        ("403 Forbidden", r#"{"errors":["fixture-secret-id"]}"#.to_owned(), VaultReadError::AccessDenied),
        ("200 OK", auth_response("", 60), VaultReadError::InvalidResponse),
        ("200 OK", auth_response("fixture-issued", 0), VaultReadError::InvalidResponse),
        ("200 OK", auth_response("fixture\ninvalid", 60), VaultReadError::InvalidResponse),
    ] {
        let (url, server) = mock_exchange(vec![response(&body, status, "")]).await;
        let backend = VaultrsBackend::new(approle_config(&url)).unwrap();
        let err = backend.read("secret", "network/zebra-rs").await.unwrap_err();
        assert_eq!(err, expected);
        assert!(!format!("{err:?}").contains("fixture"));
        assert!(server.await.unwrap()[0].starts_with("POST /v1/auth/bdd-auth/login"));
    }
}

#[tokio::test]
async fn approle_clears_token_after_denied_kv_read() {
    let (url, server) = mock_exchange(vec![
        response(&auth_response("fixture-issued", 60), "200 OK", ""),
        response(r#"{"errors":["fixture-secret-id"]}"#, "403 Forbidden", ""),
    ]).await;
    let backend = VaultrsBackend::new(approle_config(&url)).unwrap();
    assert_eq!(backend.read("secret", "network/zebra-rs").await.unwrap_err(), VaultReadError::AccessDenied);
    let client = backend.client.lock().await;
    assert!(client.middle.token.is_empty() && client.settings.token.is_empty());
    assert_eq!(server.await.unwrap().len(), 2);
}

#[tokio::test]
async fn approle_does_not_follow_login_redirect() {
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!("Location: http://{}/token-sink\r\n", target.local_addr().unwrap());
    let (url, server) = mock_exchange(vec![response(r#"{"errors":["redirect"]}"#, "307 Temporary Redirect", &location)]).await;
    let backend = VaultrsBackend::new(approle_config(&url)).unwrap();
    assert!(backend.read("secret", "network/zebra-rs").await.is_err());
    assert!(server.await.unwrap()[0].starts_with("POST /v1/auth/bdd-auth/login"));
    assert!(timeout(Duration::from_millis(250), target.accept()).await.is_err());
}

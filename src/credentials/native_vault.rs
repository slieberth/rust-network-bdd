//! Native Vault KV v2 read transport with token or AppRole authentication.
//! The client never inherits insecure TLS verification, proxies or redirects.
use super::{VaultKv2Backend, VaultKv2Secret, VaultReadError, VaultReadFuture};
use serde::Deserialize;
use std::{fmt, time::Duration};
use tracing::instrument::WithSubscriber;
use url::{Host, Url};
use vaultrs::{api::EndpointMiddleware, client::{VaultClient, VaultClientSettings}, error::ClientError};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultConfigError {
    MissingAddress,
    MissingToken,
    InvalidAddress,
    InsecureTransport,
    InvalidToken,
    InvalidAuthMethod,
    MissingRoleId,
    MissingSecretId,
    InvalidAppRoleCredential,
    InvalidAppRoleMount,
    InvalidNamespace,
    InvalidCa,
    ClientBuild,
}

impl fmt::Display for VaultConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingAddress => "VAULT_ADDR is required",
            Self::MissingToken => "VAULT_TOKEN is required",
            Self::InvalidAddress => "invalid Vault server address (origin only)",
            Self::InsecureTransport => "Vault requires HTTPS; HTTP allowed only on explicitly enabled literal loopback IP",
            Self::InvalidToken => "invalid Vault token",
            Self::InvalidAuthMethod => "BDD_VAULT_AUTH_METHOD must be token or approle",
            Self::MissingRoleId => "VAULT_ROLE_ID is required for AppRole",
            Self::MissingSecretId => "VAULT_SECRET_ID is required for AppRole",
            Self::InvalidAppRoleCredential => "invalid Vault AppRole credential",
            Self::InvalidAppRoleMount => "invalid Vault AppRole mount",
            Self::InvalidNamespace => "invalid Vault namespace",
            Self::InvalidCa => "cannot load Vault CA certificate",
            Self::ClientBuild => "cannot initialize Vault client",
        })
    }
}
impl std::error::Error for VaultConfigError {}

struct AppRoleCredentials {
    mount: String,
    role_id: Zeroizing<String>,
    secret_id: Zeroizing<String>,
}

enum VaultAuth {
    Token(Zeroizing<String>),
    AppRole(AppRoleCredentials),
}

fn valid_credential(value: &str) -> bool {
    !value.is_empty() && value.len() <= 8192 && value.bytes().all(|b| b.is_ascii_graphic())
}

struct VaultConfig {
    address: Url,
    auth: VaultAuth,
    ca_cert: Option<String>,
    namespace: Option<String>,
}

impl VaultConfig {
    fn from_lookup(mut read: impl FnMut(&str) -> Option<String>) -> Result<Self, VaultConfigError> {
        let address = read("VAULT_ADDR").ok_or(VaultConfigError::MissingAddress)?;
        let address = Url::parse(&address).map_err(|_| VaultConfigError::InvalidAddress)?;
        if address.host().is_none() || !address.username().is_empty() || address.password().is_some()
            || address.query().is_some() || address.fragment().is_some() || address.path() != "/"
        {
            return Err(VaultConfigError::InvalidAddress);
        }
        let loopback = match address.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        match address.scheme() {
            "https" => (),
            "http" if loopback && read("BDD_VAULT_ALLOW_HTTP_LOOPBACK").as_deref() == Some("1") => (),
            "http" => return Err(VaultConfigError::InsecureTransport),
            _ => return Err(VaultConfigError::InvalidAddress),
        }
        let auth = match read("BDD_VAULT_AUTH_METHOD").as_deref().unwrap_or("token") {
            "token" => {
                let token = Zeroizing::new(read("VAULT_TOKEN").filter(|s| !s.is_empty())
                    .ok_or(VaultConfigError::MissingToken)?);
                if !valid_credential(&token) { return Err(VaultConfigError::InvalidToken); }
                VaultAuth::Token(token)
            }
            "approle" => {
                // AppRole mode never reads or falls back to VAULT_TOKEN.
                let role_id = Zeroizing::new(read("VAULT_ROLE_ID").filter(|s| !s.is_empty())
                    .ok_or(VaultConfigError::MissingRoleId)?);
                let secret_id = Zeroizing::new(read("VAULT_SECRET_ID").filter(|s| !s.is_empty())
                    .ok_or(VaultConfigError::MissingSecretId)?);
                if !valid_credential(&role_id) || !valid_credential(&secret_id) {
                    return Err(VaultConfigError::InvalidAppRoleCredential);
                }
                let mount = read("BDD_VAULT_APPROLE_MOUNT").unwrap_or_else(|| "approle".into());
                if mount.len() > 1024 || !super::vault::valid_path(&mount) {
                    return Err(VaultConfigError::InvalidAppRoleMount);
                }
                VaultAuth::AppRole(AppRoleCredentials { mount, role_id, secret_id })
            }
            _ => return Err(VaultConfigError::InvalidAuthMethod),
        };
        let namespace = read("VAULT_NAMESPACE").filter(|s| !s.is_empty());
        if namespace.as_ref().is_some_and(|s| s.len() > 1024 || !s.bytes().all(|b| b.is_ascii_graphic())) {
            return Err(VaultConfigError::InvalidNamespace);
        }
        let ca_cert = read("VAULT_CACERT").filter(|s| !s.is_empty());
        if ca_cert.is_some() && address.scheme() != "https" {
            return Err(VaultConfigError::InvalidCa);
        }
        Ok(Self { address, auth, ca_cert, namespace })
    }
}

/// PINNED vaultrs 0.8 client. The private fields prevent accidental Debug of
/// vaultrs settings/middleware containing the token.
pub struct VaultrsBackend {
    client: tokio::sync::Mutex<VaultClient>,
    approle: Option<AppRoleCredentials>,
}

impl VaultrsBackend {
    /// Reads only the explicitly selected authentication configuration.
    /// No network request or AppRole login is made until read().
    pub fn from_env() -> Result<Self, VaultConfigError> {
        let config = VaultConfig::from_lookup(|name| std::env::var(name).ok())?;
        Self::new(config)
    }

    fn new(config: VaultConfig) -> Result<Self, VaultConfigError> {
        let timeout = Duration::from_secs(10);
        let mut http = reqwest::Client::builder()
            .tls_backend_rustls()
            .tls_danger_accept_invalid_certs(false)
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy();
        if let Some(path) = &config.ca_cert {
            let bytes = std::fs::read(path).map_err(|_| VaultConfigError::InvalidCa)?;
            let certificates = reqwest::Certificate::from_pem_bundle(&bytes)
                .map_err(|_| VaultConfigError::InvalidCa)?;
            if certificates.is_empty() { return Err(VaultConfigError::InvalidCa); }
            http = http.tls_certs_only(certificates);
        } else if config.address.scheme() == "http" {
            // HTTP is only permitted for explicit loopback development.
            http = http.tls_certs_only(Vec::new());
        }
        let http = http.build().map_err(|_| VaultConfigError::ClientBuild)?;
        // Use the documented public transport/middleware fields rather than
        // the default constructor, which permits redirects and proxy discovery.
        let (token, approle) = match config.auth {
            VaultAuth::Token(token) => (token.as_str().to_owned(), None),
            VaultAuth::AppRole(credentials) => (String::new(), Some(credentials)),
        };
        let settings = VaultClientSettings {
            address: config.address,
            ca_certs: config.ca_cert.into_iter().collect(),
            identity: None,
            timeout: Some(timeout),
            token,
            verify: true,
            version: 1,
            wrapping: false,
            namespace: config.namespace,
            proxy: None,
        };
        let client = VaultClient {
            http: rustify::clients::reqwest::Client::new(settings.address.as_str().trim_end_matches('/'), http),
            middle: EndpointMiddleware {
                token: settings.token.clone(), version: "v1".into(),
                wrap: None, namespace: settings.namespace.clone(),
            },
            settings,
        };
        Ok(Self { client: tokio::sync::Mutex::new(client), approle })
    }
}

impl Drop for VaultrsBackend {
    fn drop(&mut self) {
        // Only framework-owned copies; HTTP/library/OS copies may remain.
        let client = self.client.get_mut();
        clear_token(client);
    }
}

fn clear_token(client: &mut VaultClient) {
    client.settings.token.zeroize();
    client.middle.token.zeroize();
}

// Clears the AppRole token even if the KV read future is cancelled. This
// is a local memory cleanup, not server-side revocation; Vault owns the TTL.
struct AppRoleTokenScope<'a> {
    client: &'a mut VaultClient,
}

impl Drop for AppRoleTokenScope<'_> {
    fn drop(&mut self) { clear_token(self.client); }
}

#[derive(Deserialize)]
struct KvPayload {
    username: String,
    password: String,
}

fn classify(error: ClientError) -> VaultReadError {
    match error {
        ClientError::APIError { code: 401 | 403, .. } => VaultReadError::AccessDenied,
        ClientError::APIError { code: 404, .. } => VaultReadError::NotFound,
        ClientError::RestClientError { source: rustify::errors::ClientError::ServerResponseError { code: 401 | 403, .. } } => VaultReadError::AccessDenied,
        ClientError::RestClientError { source: rustify::errors::ClientError::ServerResponseError { code: 404, .. } } => VaultReadError::NotFound,
        ClientError::JsonParseError { .. } | ClientError::ResponseDataEmptyError
        | ClientError::ResponseEmptyError | ClientError::APIError { code: 400, .. } => VaultReadError::InvalidResponse,
        _ => VaultReadError::Unavailable,
    }
}

impl VaultKv2Backend for VaultrsBackend {
    fn read<'a>(&'a self, mount: &'a str, path: &'a str) -> VaultReadFuture<'a> {
        Box::pin(async move {
            if !super::vault::valid_path(mount) || !super::vault::valid_path(path) {
                return Err(VaultReadError::InvalidResponse);
            }
            // Upstream may log response warnings or error bodies. Mute tracing
            // during this future's polls; only expose sanitized error categories.
            let mut client = self.client.lock().await;
            let payload = if let Some(credentials) = &self.approle {
                // Never attach an existing token to an AppRole login.
                clear_token(&mut client);
                let auth = vaultrs::auth::approle::login(
                    &*client, &credentials.mount, &credentials.role_id, &credentials.secret_id,
                ).with_subscriber(tracing::subscriber::NoSubscriber::default())
                    .await.map_err(classify)?;
                let token = Zeroizing::new(auth.client_token);
                if !valid_credential(&token) || auth.lease_duration == 0 {
                    return Err(VaultReadError::InvalidResponse);
                }
                // Each logical read obtains its own finite-lived token. No
                // retry, refresh, fallback, token file or global env mutation.
                let scope = AppRoleTokenScope { client: &mut *client };
                scope.client.settings.token = token.as_str().to_owned();
                scope.client.middle.token = token.as_str().to_owned();
                drop(token);
                vaultrs::kv2::read::<KvPayload>(&*scope.client, mount, path)
                    .with_subscriber(tracing::subscriber::NoSubscriber::default())
                    .await.map_err(classify)?
            } else {
                vaultrs::kv2::read::<KvPayload>(&*client, mount, path)
                    .with_subscriber(tracing::subscriber::NoSubscriber::default())
                    .await.map_err(classify)?
            };
            VaultKv2Secret::new(payload.username, payload.password)
        })
    }
}

#[cfg(test)]
mod tests;

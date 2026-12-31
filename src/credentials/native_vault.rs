//! Native, read-only Vault KV v2 transport. Configuration is explicit;
//! the client never inherits insecure TLS verification, proxies or redirects.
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
            Self::InvalidNamespace => "invalid Vault namespace",
            Self::InvalidCa => "cannot load Vault CA certificate",
            Self::ClientBuild => "cannot initialize Vault client",
        })
    }
}
impl std::error::Error for VaultConfigError {}

struct VaultConfig {
    address: Url,
    token: Zeroizing<String>,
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
        let token = Zeroizing::new(read("VAULT_TOKEN").filter(|s| !s.is_empty())
            .ok_or(VaultConfigError::MissingToken)?);
        if token.len() > 8192 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(VaultConfigError::InvalidToken);
        }
        let namespace = read("VAULT_NAMESPACE").filter(|s| !s.is_empty());
        if namespace.as_ref().is_some_and(|s| s.len() > 1024 || !s.bytes().all(|b| b.is_ascii_graphic())) {
            return Err(VaultConfigError::InvalidNamespace);
        }
        let ca_cert = read("VAULT_CACERT").filter(|s| !s.is_empty());
        if ca_cert.is_some() && address.scheme() != "https" {
            return Err(VaultConfigError::InvalidCa);
        }
        Ok(Self { address, token, ca_cert, namespace })
    }
}

/// PINNED vaultrs 0.8 client. The private fields prevent accidental Debug of
/// vaultrs settings/middleware containing the token.
pub struct VaultrsBackend {
    client: VaultClient,
}

impl VaultrsBackend {
    /// Reads the token only when a Vault reference is selected. No request is
    /// made until read(); no root token, implicit token-file or AppRole login.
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
        let settings = VaultClientSettings {
            address: config.address,
            ca_certs: config.ca_cert.into_iter().collect(),
            identity: None,
            timeout: Some(timeout),
            token: config.token.as_str().to_owned(),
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
        Ok(Self { client })
    }
}

impl Drop for VaultrsBackend {
    fn drop(&mut self) {
        // Only framework-owned copies; HTTP/library/OS copies may remain.
        self.client.settings.token.zeroize();
        self.client.middle.token.zeroize();
    }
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
            let payload = vaultrs::kv2::read::<KvPayload>(&self.client, mount, path)
                .with_subscriber(tracing::subscriber::NoSubscriber::default())
                .await.map_err(classify)?;
            VaultKv2Secret::new(payload.username, payload.password)
        })
    }
}

#[cfg(test)]
mod tests;

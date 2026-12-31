//! Native HTTP transport independent of the CLI adaptors.
use crate::{
    credentials::{CredentialProvider, SshAuthentication},
    inventory::{CredentialRef, RestAuthRef, RestEndpoint},
};
use reqwest::{Client, Method, header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE}};
use std::{fmt, time::Duration};
use tracing::instrument::WithSubscriber;
use url::Url;
use zeroize::Zeroizing;

const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestError {
    Configuration, Credentials, Method, Path, Header, RequestTooLarge,
    Transport, Timeout, ResponseTooLarge, InvalidUtf8,
}
impl fmt::Display for RestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration => "invalid REST endpoint or client configuration",
            Self::Credentials => "REST credential resolution failed",
            Self::Method => "unsupported REST method",
            Self::Path => "REST path must stay on the configured origin",
            Self::Header => "invalid or reserved REST header",
            Self::RequestTooLarge => "REST request exceeds 1 MiB",
            Self::Transport => "REST transport failed",
            Self::Timeout => "REST request timed out",
            Self::ResponseTooLarge => "REST response exceeds 1 MiB",
            Self::InvalidUtf8 => "REST response is not UTF-8",
        })
    }
}
impl std::error::Error for RestError {}
fn transport_error(e: reqwest::Error) -> RestError {
    if e.is_timeout() { RestError::Timeout } else { RestError::Transport }
}

enum Auth {
    None,
    Basic(Zeroizing<String>, Zeroizing<String>),
    Bearer(Zeroizing<String>),
}

fn env_secret(name: &str) -> Result<Zeroizing<String>, RestError> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
        .map(Zeroizing::new).ok_or(RestError::Credentials)
}

pub struct RestAdaptor {
    client: Client,
    origin: Url,
    auth: Auth,
}
impl fmt::Debug for RestAdaptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestAdaptor").finish_non_exhaustive()
    }
}

pub struct RestRequest {
    pub method: String,
    pub path: String,
    pub headers: HeaderMap,
    pub body: Option<String>,
}
impl fmt::Debug for RestRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestRequest").finish_non_exhaustive()
    }
}
impl RestRequest {
    pub fn new(method: impl Into<String>, path: impl Into<String>) -> Self {
        Self { method: method.into(), path: path.into(), headers: HeaderMap::new(), body: None }
    }

    pub fn header(&mut self, name: &str, value: &str) -> Result<(), RestError> {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| RestError::Header)?;
        validate_header(&name)?;
        let mut value = HeaderValue::from_str(value).map_err(|_| RestError::Header)?;
        value.set_sensitive(true);
        self.headers.insert(name, value);
        Ok(())
    }

    pub fn json_body(&mut self, body: &serde_json::Value) {
        self.body = Some(body.to_string());
        self.headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    }
}
fn validate_header(name: &HeaderName) -> Result<(), RestError> {
    if matches!(name.as_str(), "authorization" | "proxy-authorization" | "host"
        | "cookie" | "content-length" | "transfer-encoding" | "connection" | "upgrade"
        | "expect" | "te" | "trailer" | "proxy-connection") {
        return Err(RestError::Header);
    }
    Ok(())
}

pub struct RestResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}
impl fmt::Debug for RestResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestResponse").field("status", &self.status)
            .field("body_bytes", &self.body.len()).finish_non_exhaustive()
    }
}

impl RestAdaptor {
    pub async fn from_endpoint(endpoint: &RestEndpoint, vault: Option<&dyn CredentialProvider>) -> Result<Self, RestError> {
        let origin = endpoint.validated_url().map_err(|_| RestError::Configuration)?;
        let timeout = Duration::from_secs(endpoint.timeout_seconds);
        let mut builder = Client::builder()
            .timeout(timeout).connect_timeout(timeout.min(Duration::from_secs(5)))
            .redirect(reqwest::redirect::Policy::none()).no_proxy();
        if let Some(path) = &endpoint.ca_cert {
            let pem = std::fs::read(path).map_err(|_| RestError::Configuration)?;
            let certs = reqwest::Certificate::from_pem_bundle(&pem).map_err(|_| RestError::Configuration)?;
            if certs.is_empty() { return Err(RestError::Configuration); }
            builder = builder.tls_certs_only(certs);
        }
        let client = builder.build().map_err(|_| RestError::Configuration)?;
        let auth = match &endpoint.auth {
            RestAuthRef::None => Auth::None,
            RestAuthRef::BasicEnv { username_env, password_env } =>
                Auth::Basic(env_secret(username_env)?, env_secret(password_env)?),
            RestAuthRef::BearerEnv { token_env } => Auth::Bearer(env_secret(token_env)?),
            RestAuthRef::BasicVault { mount, path } => {
                let reference = CredentialRef::Vault { mount: mount.clone(), path: path.clone() };
                let (username, auth) = vault.ok_or(RestError::Credentials)?
                    .resolve(&reference).await.map_err(|_| RestError::Credentials)?.into_parts();
                match auth {
                    SshAuthentication::Password(password) => Auth::Basic(Zeroizing::new(username), password),
                    _ => return Err(RestError::Credentials),
                }
            }
        };
        match &auth {
            Auth::Basic(user, _) if user.contains(':') || user.chars().any(char::is_control) =>
                return Err(RestError::Credentials),
            Auth::Bearer(token) if !token.bytes().all(|b| b.is_ascii_graphic()) =>
                return Err(RestError::Credentials),
            _ => (),
        }
        Ok(Self { client, origin, auth })
    }

    fn destination(&self, path: &str) -> Result<Url, RestError> {
        if !path.starts_with('/') || path.starts_with("//") || path.contains('\\')
            || path.chars().any(char::is_control) || path.contains('#') {
            return Err(RestError::Path);
        }
        let target = self.origin.join(path).map_err(|_| RestError::Path)?;
        if target.origin() != self.origin.origin() || target.fragment().is_some()
            || !target.username().is_empty() || target.password().is_some() {
            return Err(RestError::Path);
        }
        Ok(target)
    }

    /// Does not interpret non-2xx as transport errors: negative API tests may
    /// assert 401, 404, 409 etc. Redirects are returned, never followed.
    pub async fn execute(&self, mut request: RestRequest) -> Result<RestResponse, RestError> {
        let method = match request.method.as_str() {
            "GET" => Method::GET, "POST" => Method::POST, "PUT" => Method::PUT,
            "PATCH" => Method::PATCH, "DELETE" => Method::DELETE,
            "HEAD" => Method::HEAD, "OPTIONS" => Method::OPTIONS,
            _ => return Err(RestError::Method),
        };
        let target = self.destination(&request.path)?;
        for (name, value) in request.headers.iter_mut() {
            validate_header(name)?;
            value.set_sensitive(true);
        }
        if request.body.as_ref().is_some_and(|b| b.len() > MAX_BODY_BYTES) {
            return Err(RestError::RequestTooLarge);
        }
        let mut builder = self.client.request(method, target).headers(request.headers);
        builder = match &self.auth {
            Auth::None => builder,
            Auth::Basic(user, password) => builder.basic_auth(user.as_str(), Some(password.as_str())),
            Auth::Bearer(token) => builder.bearer_auth(token.as_str()),
        };
        if let Some(body) = request.body { builder = builder.body(body); }

        // Do not forward upstream tracing (which could contain URLs/headers).
        async move {
            let mut response = builder.send().await.map_err(transport_error)?;
            let status = response.status().as_u16();
            let mut headers = response.headers().clone();
            for (_, value) in headers.iter_mut() { value.set_sensitive(true); }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
                if chunk.len() > MAX_BODY_BYTES - bytes.len() { return Err(RestError::ResponseTooLarge); }
                bytes.extend_from_slice(&chunk);
            }
            let body = String::from_utf8(bytes).map_err(|_| RestError::InvalidUtf8)?;
            Ok(RestResponse { status, headers, body })
        }.with_subscriber(tracing::subscriber::NoSubscriber::default()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};

    fn endpoint(base_url: String) -> RestEndpoint {
        RestEndpoint { base_url, timeout_seconds: 3, allow_http: true,
            auth: RestAuthRef::None, ca_cert: None }
    }

    async fn mock(response: &'static str) -> (RestEndpoint, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = endpoint(format!("http://{}", listener.local_addr().unwrap()));
        let server = tokio::spawn(async move {
            tokio::time::timeout(Duration::from_secs(5), async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = vec![];
                let end = loop {
                    let mut buf = [0; 1024];
                    let count = socket.read(&mut buf).await.unwrap();
                    assert!(count > 0);
                    bytes.extend_from_slice(&buf[..count]);
                    if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
                    assert!(bytes.len() <= 16384);
                };
                let head = String::from_utf8_lossy(&bytes[..end]);
                let length = head.lines().filter_map(|line| line.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
                while bytes.len() < end + length {
                    let mut buf = [0; 1024];
                    let count = socket.read(&mut buf).await.unwrap();
                    assert!(count > 0);
                    bytes.extend_from_slice(&buf[..count]);
                }
                socket.write_all(response.as_bytes()).await.unwrap();
                String::from_utf8(bytes).unwrap()
            }).await.unwrap()
        });
        (config, server)
    }

    #[tokio::test]
    async fn sends_method_headers_and_json_and_retains_non_success_status() {
        let (config, server) = mock("HTTP/1.1 409 Conflict\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await;
        let adaptor = RestAdaptor::from_endpoint(&config, None).await.unwrap();
        let mut request = RestRequest::new("PATCH", "/api/devices?name=r1");
        request.header("x-test", "example").unwrap();
        request.json_body(&serde_json::json!({"name":"r1"}));
        let response = adaptor.execute(request).await.unwrap();
        assert_eq!(response.status, 409);
        assert_eq!(response.body, "{}");
        assert_eq!(response.headers.get("content-type").unwrap(), "application/json");
        let received = server.await.unwrap();
        assert!(received.starts_with("PATCH /api/devices?name=r1 HTTP/1.1\r\n"));
        assert!(received.to_ascii_lowercase().contains("x-test: example"));
        assert!(received.ends_with(r#"{"name":"r1"}"#));
    }

    #[tokio::test]
    async fn refuses_cross_origin_and_reserved_headers_before_network() {
        let adaptor = RestAdaptor::from_endpoint(&endpoint("http://127.0.0.1:1".into()), None).await.unwrap();
        for path in ["https://example.com/", "//example.com/", "/\\example.com/", "/x#fragment"] {
            assert_eq!(adaptor.execute(RestRequest::new("GET", path)).await.unwrap_err(), RestError::Path);
        }
        let mut request = RestRequest::new("GET", "/");
        assert_eq!(request.header("authorization", "not-a-real-secret"), Err(RestError::Header));
        request.headers.insert("host", HeaderValue::from_static("example.com"));
        assert_eq!(adaptor.execute(request).await.unwrap_err(), RestError::Header);
        assert_eq!(adaptor.execute(RestRequest::new("CONNECT", "/")).await.unwrap_err(), RestError::Method);
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let (config, server) = mock("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        let adaptor = RestAdaptor::from_endpoint(&config, None).await.unwrap();
        let response = adaptor.execute(RestRequest::new("GET", "/")).await.unwrap();
        assert_eq!(response.status, 302);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn vault_basic_uses_existing_provider_interface() {
        use crate::credentials::{CredentialFuture, Credentials};
        struct FakeProvider;
        impl CredentialProvider for FakeProvider {
            fn resolve<'a>(&'a self, reference: &'a CredentialRef) -> CredentialFuture<'a> {
                Box::pin(async move {
                    assert!(matches!(reference, CredentialRef::Vault { mount, path }
                        if mount == "secret" && path == "network/api"));
                    Credentials::password("user".into(), "pass".into())
                })
            }
        }
        let (mut config, server) = mock("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        config.auth = RestAuthRef::BasicVault { mount: "secret".into(), path: "network/api".into() };
        assert_eq!(RestAdaptor::from_endpoint(&config, None).await.unwrap_err(), RestError::Credentials);
        let adaptor = RestAdaptor::from_endpoint(&config, Some(&FakeProvider)).await.unwrap();
        adaptor.execute(RestRequest::new("GET", "/")).await.unwrap();
        assert!(server.await.unwrap().contains("authorization: Basic dXNlcjpwYXNz"));
    }
}

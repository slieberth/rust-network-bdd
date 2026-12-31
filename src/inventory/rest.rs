//! Separate, typed REST endpoint inventory. No credential lookup or network I/O.
use super::{InventoryError, yaml};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt, fs::File, io::Read, path::Path};
use url::{Host, Url};

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum RestAuthRef {
    None,
    BasicEnv { username_env: String, password_env: String },
    BearerEnv { token_env: String },
    BasicVault { mount: String, path: String },
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestEndpoint {
    pub base_url: String,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default)]
    pub allow_http: bool,
    pub auth: RestAuthRef,
    pub ca_cert: Option<String>,
}

fn default_timeout() -> u64 { 10 }

impl fmt::Debug for RestEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestEndpoint").finish_non_exhaustive()
    }
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 &&
        s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn valid_env(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn valid_path(s: &str) -> bool {
    s.len() <= 1024 && s.split('/').all(|part| valid_name(part) && !matches!(part, "." | ".."))
}

impl RestEndpoint {
    /// Origin only; explicit HTTP opt-in. Credentials over cleartext HTTP are
    /// permitted only on literal loopback addresses for disposable labs.
    pub fn validated_url(&self) -> Result<Url, &'static str> {
        let url = Url::parse(&self.base_url).map_err(|_| "invalid base URL")?;
        if url.host().is_none() || !url.username().is_empty() || url.password().is_some()
            || url.query().is_some() || url.fragment().is_some() || url.path() != "/" {
            return Err("REST base URL must be an origin without credentials");
        }
        let loopback = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        match url.scheme() {
            "https" => (),
            "http" if self.allow_http && (loopback || matches!(&self.auth, RestAuthRef::None)) => (),
            _ => return Err("REST requires HTTPS or explicitly allowed lab HTTP"),
        }
        if !(1..=300).contains(&self.timeout_seconds) {
            return Err("invalid REST timeout");
        }
        if self.ca_cert.as_ref().is_some_and(|s| s.is_empty() || url.scheme() != "https") {
            return Err("invalid REST CA configuration");
        }
        let valid_auth = match &self.auth {
            RestAuthRef::None => true,
            RestAuthRef::BasicEnv { username_env, password_env } =>
                valid_env(username_env) && valid_env(password_env),
            RestAuthRef::BearerEnv { token_env } => valid_env(token_env),
            RestAuthRef::BasicVault { mount, path } => valid_path(mount) && valid_path(path),
        };
        if !valid_auth { return Err("invalid REST credential reference"); }
        Ok(url)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(deserialize_with = "yaml::unique_map")]
    endpoints: BTreeMap<String, RestEndpoint>,
}

pub struct RestInventory {
    endpoints: BTreeMap<String, RestEndpoint>,
}

impl fmt::Debug for RestInventory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestInventory").field("endpoint_count", &self.endpoints.len()).finish()
    }
}

impl RestInventory {
    pub fn from_yaml(input: &str) -> Result<Self, InventoryError> {
        if input.len() > yaml::MAX_BYTES { return Err(InventoryError::TooLarge); }
        let doc: Document = serde_yaml_ng::from_str(input).map_err(|error| {
            let (line, column) = error.location().map_or((0, 0), |loc| (loc.line(), loc.column()));
            InventoryError::InvalidYaml { line, column }
        })?;
        if doc.endpoints.is_empty() { return Err(InventoryError::EmptyInventory); }
        for (name, endpoint) in &doc.endpoints {
            if !valid_name(name) { return Err(InventoryError::InvalidName); }
            endpoint.validated_url().map_err(|_| InventoryError::InvalidField {
                host: name.clone(), field: "REST endpoint configuration",
            })?;
        }
        Ok(Self { endpoints: doc.endpoints })
    }

    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, InventoryError> {
        let file = File::open(path).map_err(|_| InventoryError::ReadFailed)?;
        let mut input = Vec::new();
        file.take((yaml::MAX_BYTES + 1) as u64).read_to_end(&mut input)
            .map_err(|_| InventoryError::ReadFailed)?;
        if input.len() > yaml::MAX_BYTES { return Err(InventoryError::TooLarge); }
        Self::from_yaml(std::str::from_utf8(&input).map_err(|_| InventoryError::InvalidYaml {
            line: 0, column: 0,
        })?)
    }

    pub fn resolve(&self, name: &str) -> Result<&RestEndpoint, InventoryError> {
        self.endpoints.get(name).ok_or(InventoryError::UnknownHost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_named_endpoint_without_reading_credentials() {
        let inventory = RestInventory::from_yaml(
            "endpoints:\n  netbox:\n    base_url: https://netbox.example\n    auth: {type: bearer-env, token_env: NEVER_READ_AT_PARSE}\n"
        ).unwrap();
        assert_eq!(inventory.resolve("netbox").unwrap().timeout_seconds, 10);
        assert!(inventory.resolve("missing").is_err());
    }

    #[test]
    fn rejects_duplicates_and_invalid_transport() {
        for input in [
            "endpoints: {x: {base_url: 'https://a.example', auth: {type: none}}, x: {base_url: 'https://b.example', auth: {type: none}}}",
            "endpoints: {x: {base_url: 'http://remote.example', allow_http: true, auth: {type: bearer-env, token_env: TOKEN}}}",
            "endpoints: {x: {base_url: 'https://user:pass@remote.example', auth: {type: none}}}",
            "endpoints: {x: {base_url: 'http://127.0.0.1', auth: {type: none}}}",
        ] {
            assert!(RestInventory::from_yaml(input).is_err());
        }
    }

    #[test]
    fn explicit_loopback_http_is_allowed() {
        assert!(RestInventory::from_yaml(
            "endpoints: {x: {base_url: 'http://127.0.0.1:8000', allow_http: true, auth: {type: none}}}"
        ).is_ok());
    }
}

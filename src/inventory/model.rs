use serde::Deserialize;
use std::{collections::BTreeMap, fmt};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Adaptor {
    Ssh,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Linux,
    ZebraRs,
    Ios,
}

/// References only. Actual credentials are never loaded by the inventory.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "provider", rename_all = "kebab-case", deny_unknown_fields)]
pub enum CredentialRef {
    Vault { mount: String, path: String },
    Environment { username_env: String, key_env: String },
    EnvironmentPassword { username_env: String, password_env: String },
}

impl CredentialRef {
    pub fn provider(&self) -> &'static str {
        match self {
            Self::Vault { .. } => "vault",
            Self::Environment { .. } => "environment",
            Self::EnvironmentPassword { .. } => "environment-password",
        }
    }
}

impl fmt::Debug for CredentialRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialRef")
            .field("provider", &self.provider())
            .finish_non_exhaustive()
    }
}

/// Fully resolved, validated connection metadata (not an authenticated session).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedHost {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub adaptor: Adaptor,
    pub platform: Platform,
    pub prepare: bool,
    pub connect_timeout: u64,
    pub host_fingerprint: String,
    pub credentials: CredentialRef,
    pub groups: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct HostVars {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub adaptor: Option<Adaptor>,
    pub platform: Option<Platform>,
    pub prepare: Option<bool>,
    pub connect_timeout: Option<u64>,
    pub host_fingerprint: Option<String>,
    pub credentials: Option<CredentialRef>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Group {
    pub vars: HostVars,
    #[serde(deserialize_with = "super::yaml::unique_map")]
    pub hosts: BTreeMap<String, Option<HostVars>>,
    #[serde(deserialize_with = "super::yaml::unique_map")]
    pub children: BTreeMap<String, Group>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    pub all: Group,
}

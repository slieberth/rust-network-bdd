//! Offline inventory parsing and deterministic host resolution.
mod model;
mod resolver;
mod yaml;
mod rest;
pub use rest::{RestAuthRef, RestEndpoint, RestInventory};

pub use model::{Adaptor, CredentialRef, Platform, ResolvedHost};

use std::{collections::BTreeMap, fmt, fs::File, io::Read, path::Path};

#[derive(Debug, PartialEq, Eq)]
pub enum InventoryError {
    ReadFailed,
    TooLarge,
    InvalidYaml { line: usize, column: usize },
    InvalidName,
    DuplicateGroup(String),
    TooDeep,
    EmptyInventory,
    UnknownHost,
    Conflict { host: String, field: &'static str },
    InvalidField { host: String, field: &'static str },
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadFailed => f.write_str("cannot read inventory"),
            Self::TooLarge => f.write_str("inventory exceeds 1 MiB"),
            Self::InvalidYaml { line, column } =>
                write!(f, "invalid inventory YAML or schema at line {line}, column {column}"),
            Self::InvalidName => f.write_str("invalid inventory host or group name"),
            Self::DuplicateGroup(group) => write!(f, "duplicate inventory group: {group}"),
            Self::TooDeep => f.write_str("inventory group nesting exceeds 16 levels"),
            Self::EmptyInventory => f.write_str("inventory has no hosts"),
            Self::UnknownHost => f.write_str("unknown inventory host"),
            Self::Conflict { host, field } =>
                write!(f, "conflicting values at equal precedence for host {host}: {field}"),
            Self::InvalidField { host, field } =>
                write!(f, "missing or invalid field for host {host}: {field}"),
        }
    }
}

impl std::error::Error for InventoryError {}

/// Immutable inventory, validated in its entirety before any host is exposed.
pub struct Inventory {
    hosts: BTreeMap<String, ResolvedHost>,
}

impl fmt::Debug for Inventory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inventory").field("host_count", &self.hosts.len()).finish()
    }
}

impl Inventory {
    pub fn from_yaml(input: &str) -> Result<Self, InventoryError> {
        let doc = yaml::parse(input)?;
        Ok(Self { hosts: resolver::resolve_all(&doc.all)? })
    }

    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, InventoryError> {
        let file = File::open(path).map_err(|_| InventoryError::ReadFailed)?;
        let mut input = Vec::new();
        file.take((yaml::MAX_BYTES + 1) as u64)
            .read_to_end(&mut input).map_err(|_| InventoryError::ReadFailed)?;
        if input.len() > yaml::MAX_BYTES {
            return Err(InventoryError::TooLarge);
        }
        Self::from_yaml(std::str::from_utf8(&input).map_err(|_| InventoryError::InvalidYaml {
            line: 0, column: 0,
        })?)
    }

    pub fn resolve(&self, name: &str) -> Result<&ResolvedHost, InventoryError> {
        self.hosts.get(name).ok_or(InventoryError::UnknownHost)
    }

    pub fn hosts(&self) -> impl Iterator<Item = &ResolvedHost> {
        self.hosts.values()
    }
}

#[cfg(test)]
mod tests;

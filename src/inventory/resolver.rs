use super::{InventoryError, model::{Adaptor, CredentialRef, Group, HostVars, Platform, ResolvedHost}};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Candidate {
    levels: BTreeMap<usize, HostVars>,
    host: HostVars,
    groups: BTreeSet<String>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn valid_path(path: &str) -> bool {
    path.split('/').all(|segment| valid_name(segment) && !matches!(segment, "." | ".."))
}

fn valid_env(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn valid_fingerprint(value: &str) -> bool {
    value.strip_prefix("SHA256:").is_some_and(|hash| {
        hash.len() == 43 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
            && hash.as_bytes().last().is_some_and(|b| b"AEIMQUYcgkosw048".contains(b))
    })
}

impl HostVars {
    /// Equal precedence accepts identical or complementary values, never a
    /// silent overwrite. Credentials are treated as one atomic reference.
    fn merge_equal(&mut self, other: &Self, host: &str) -> Result<(), InventoryError> {
        macro_rules! field {
            ($field:ident) => {
                if let Some(value) = &other.$field {
                    if self.$field.as_ref().is_some_and(|existing| existing != value) {
                        return Err(InventoryError::Conflict {
                            host: host.to_owned(), field: stringify!($field),
                        });
                    }
                    self.$field = Some(value.clone());
                }
            };
        }
        field!(host);
        field!(port);
        field!(adaptor);
        field!(platform);
        field!(prepare);
        field!(connect_timeout);
        field!(host_fingerprint);
        field!(credentials);
        Ok(())
    }

    fn overlay(&mut self, other: Self) {
        macro_rules! field {
            ($field:ident) => {
                if other.$field.is_some() {
                    self.$field = other.$field;
                }
            };
        }
        field!(host);
        field!(port);
        field!(adaptor);
        field!(platform);
        field!(prepare);
        field!(connect_timeout);
        field!(host_fingerprint);
        field!(credentials);
    }

    fn finish(self, name: String, groups: BTreeSet<String>) -> Result<ResolvedHost, InventoryError> {
        let invalid = |field| InventoryError::InvalidField { host: name.clone(), field };
        let host = self.host.filter(|s| !s.is_empty() && s.len() <= 253
            && !s.chars().any(|c| c.is_whitespace() || c.is_control()))
            .ok_or_else(|| invalid("host"))?;
        let port = self.port.unwrap_or(22);
        if port == 0 { return Err(invalid("port")); }
        let connect_timeout = self.connect_timeout.unwrap_or(10);
        if !(1..=300).contains(&connect_timeout) { return Err(invalid("connect_timeout")); }
        let platform = self.platform.ok_or_else(|| invalid("platform"))?;
        let prepare = self.prepare.unwrap_or(false);
        if prepare && platform != Platform::Ios { return Err(invalid("prepare")); }
        let host_fingerprint = self.host_fingerprint.filter(|s| valid_fingerprint(s))
            .ok_or_else(|| invalid("host_fingerprint"))?;
        let credentials = self.credentials.ok_or_else(|| invalid("credentials"))?;
        let valid_credentials = match &credentials {
            CredentialRef::Vault { mount, path } => valid_path(mount) && valid_path(path),
            CredentialRef::Environment { username_env, key_env } =>
                valid_env(username_env) && valid_env(key_env),
            CredentialRef::EnvironmentPassword { username_env, password_env } =>
                valid_env(username_env) && valid_env(password_env) && username_env != password_env,
        };
        if !valid_credentials { return Err(invalid("credentials")); }
        Ok(ResolvedHost {
            name, host, port, adaptor: self.adaptor.unwrap_or(Adaptor::Ssh), platform,
            prepare, connect_timeout, host_fingerprint, credentials, groups: groups.into_iter().collect(),
        })
    }
}

fn collect<'a>(
    name: &'a str,
    group: &'a Group,
    ancestors: &mut Vec<(&'a str, &'a HostVars)>,
    seen: &mut BTreeSet<String>,
    candidates: &mut BTreeMap<String, Candidate>,
) -> Result<(), InventoryError> {
    if ancestors.len() > 16 { return Err(InventoryError::TooDeep); }
    if !valid_name(name) { return Err(InventoryError::InvalidName); }
    if !seen.insert(name.to_owned()) {
        return Err(InventoryError::DuplicateGroup(name.to_owned()));
    }
    ancestors.push((name, &group.vars));
    for (host, vars) in &group.hosts {
        if !valid_name(host) { return Err(InventoryError::InvalidName); }
        let candidate = candidates.entry(host.clone()).or_default();
        for (depth, (group_name, values)) in ancestors.iter().enumerate() {
            candidate.groups.insert((*group_name).to_owned());
            candidate.levels.entry(depth).or_default().merge_equal(values, host)?;
        }
        if let Some(vars) = vars {
            candidate.host.merge_equal(vars, host)?;
        }
    }
    for (child_name, child) in &group.children {
        collect(child_name, child, ancestors, seen, candidates)?;
    }
    ancestors.pop();
    Ok(())
}

pub(super) fn resolve_all(root: &Group) -> Result<BTreeMap<String, ResolvedHost>, InventoryError> {
    let mut candidates = BTreeMap::new();
    collect("all", root, &mut Vec::new(), &mut BTreeSet::new(), &mut candidates)?;
    if candidates.is_empty() { return Err(InventoryError::EmptyInventory); }
    candidates.into_iter().map(|(name, candidate)| {
        let mut effective = HostVars::default();
        for (_, vars) in candidate.levels {
            effective.overlay(vars);
        }
        effective.overlay(candidate.host);
        let host = effective.finish(name.clone(), candidate.groups)?;
        Ok((name, host))
    }).collect()
}

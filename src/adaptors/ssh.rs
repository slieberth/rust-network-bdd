//! SSH adaptors for one-shot commands and explicit scenario-scoped sessions.

use std::{fmt, io, path::PathBuf, time::Duration};

use router_connect_rs::{
    BatchCancellation, ConnectConfig, SessionJob, SessionManager,
    SessionPlan, VendorDriver, vendors::{ios::IosDriver, linux::LinuxDriver, zebra_rs::ZebraRsDriver},
    CommandOptions, DiscoveryOptions, PreparationOptions, RegistryOptions, SessionRegistry, SessionState,
};

use super::local_shell::ShellOutput;
use crate::{credentials::{CredentialProvider, SshAuthentication}, inventory::{Platform, ResolvedHost}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshProfile {
    Linux,
    ZebraRs,
    Ios,
}

impl SshProfile {
    pub fn parse(name: &str) -> io::Result<Self> {
        match name {
            "linux" => Ok(Self::Linux),
            "zebra-rs" => Ok(Self::ZebraRs),
            "ios" => Ok(Self::Ios),
            _ => Err(invalid("unsupported SSH profile (use linux, zebra-rs or ios)")),
        }
    }

    fn driver(self) -> &'static dyn VendorDriver {
        match self {
            Self::Linux => &LinuxDriver,
            Self::ZebraRs => &ZebraRsDriver,
            Self::Ios => &IosDriver,
        }
    }
}

pub struct SshAdaptor {
    config: ConnectConfig,
    authentication: SshAuthentication,
    profile: SshProfile,
    prepare: bool,
}

// Do not expose host details or key paths via Cucumber's Debug output.
impl fmt::Debug for SshAdaptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshAdaptor")
            .field("profile", &self.profile)
            .field("authentication", &self.authentication.kind())
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

impl SshAdaptor {
    /// Local configuration validation only: no network or key loading.
    pub fn new(config: ConnectConfig, key_path: PathBuf, profile: SshProfile) -> io::Result<Self> {
        config.validate().map_err(|e| invalid(e.to_string()))?;
        if key_path.as_os_str().is_empty() {
            return Err(invalid("SSH key path is required"));
        }
        Ok(Self { config, authentication: SshAuthentication::PrivateKey(key_path), profile, prepare: false })
    }

    /// The caller must independently verify the host fingerprint. Use a
    /// dedicated authorized lab key; no secret is supplied in a feature file.
    pub fn from_env(profile: SshProfile) -> io::Result<Self> {
        fn required(name: &str) -> io::Result<String> {
            std::env::var(name).map_err(|_| invalid(format!("missing {name}")))
        }

        let port = match std::env::var("BDD_SSH_PORT") {
            Ok(value) => value.parse::<u16>().map_err(|_| invalid("invalid BDD_SSH_PORT"))?,
            Err(std::env::VarError::NotPresent) => 22,
            Err(_) => return Err(invalid("invalid BDD_SSH_PORT")),
        };
        let config = ConnectConfig {
            host: required("BDD_SSH_HOST")?,
            port,
            username: required("BDD_SSH_USERNAME")?,
            host_fingerprints: vec![required("BDD_SSH_FINGERPRINT")?],
            connect_timeout: Duration::from_secs(10),
            terminal: "vt100".into(),
            columns: 120,
            rows: 100,
        };
        Self::new(config, PathBuf::from(required("BDD_SSH_KEY")?), profile)
    }

    /// Resolve credentials explicitly and construct an adaptor without opening
    /// SSH. The selected provider may perform a credential backend request.
    /// No implicit fallback to the legacy BDD_SSH_* configuration.
    pub async fn from_inventory(host: &ResolvedHost, provider: &dyn CredentialProvider) -> io::Result<Self> {
        let profile = match host.platform {
            Platform::Linux => SshProfile::Linux,
            Platform::ZebraRs => SshProfile::ZebraRs,
            Platform::Ios => SshProfile::Ios,
        };
        if host.prepare && profile != SshProfile::Ios {
            return Err(invalid("session preparation is supported only for ios"));
        }
        let mut config = ConnectConfig {
            host: host.host.clone(),
            port: host.port,
            username: "pending-credential".into(),
            host_fingerprints: vec![host.host_fingerprint.clone()],
            connect_timeout: Duration::from_secs(host.connect_timeout),
            terminal: "vt100".into(),
            columns: 120,
            rows: 100,
        };
        // Validate non-secret connection metadata before asking any provider.
        if !(1..=300).contains(&host.connect_timeout) {
            return Err(invalid("invalid inventory connect timeout"));
        }
        config.validate().map_err(|_| invalid("invalid inventory SSH configuration"))?;
        let (username, authentication) = provider.resolve(&host.credentials).await
            .map_err(io::Error::other)?.into_parts();
        config.username = username;
        config.validate().map_err(|_| invalid("invalid resolved SSH configuration"))?;
        Ok(Self { config, authentication, profile, prepare: host.prepare })
    }

    fn connection_config(&self) -> ConnectConfig {
        ConnectConfig {
            host: self.config.host.clone(),
            port: self.config.port,
            username: self.config.username.clone(),
            host_fingerprints: self.config.host_fingerprints.clone(),
            connect_timeout: self.config.connect_timeout,
            terminal: self.config.terminal.clone(),
            columns: self.config.columns,
            rows: self.config.rows,
        }
    }

    /// Execute a single interactive CLI command using verified echo and
    /// Hybrid completion. Failed framing or device rejection is an error,
    /// never a successful partial result. SessionManager owns cleanup.
    pub async fn get_cli_output(&self, command: &str) -> io::Result<ShellOutput> {
        let auth = self.authentication.to_router_auth();
        let mut plan = SessionPlan::new(self.profile.driver(), vec![command.to_owned()]);
        if self.prepare {
            plan.preparation = Some(PreparationOptions::default());
        }
        let job = SessionJob::new("bdd-ssh", self.connection_config(), auth, plan);
        let manager = SessionManager::new(1).map_err(|e| io::Error::other(e.to_string()))?;
        let mut reports = manager.run(vec![job], &BatchCancellation::new()).await
            .map_err(|_| io::Error::other("SSH session manager failed"))?;
        let report = reports.pop().ok_or_else(|| io::Error::other("missing SSH report"))?;
        if !report.succeeded() {
            return Err(io::Error::other(format!(
                "SSH command failed: {:?} (cleanup failure: {})",
                report.outcome, report.cleanup_error.is_some()
            )));
        }
        let record = report.commands.first()
            .ok_or_else(|| io::Error::other("missing SSH command result"))?;
        if !record.result.completed() || record.device_error.is_some() {
            return Err(io::Error::other("SSH command did not complete successfully"));
        }
        // An interactive PTY has no reliable POSIX exit status or separately
        // identifiable stderr. stdout is normalized CLI payload, not raw bytes.
        Ok(ShellOutput {
            stdout: record.result.output(),
            stderr: String::new(),
            exit_code: None,
        })
    }
}

/// A single explicitly opened SSH session owned by one BDD scenario.
/// The registry is never shared between scenarios and never reconnects implicitly.
pub struct PersistentSshSession {
    registry: SessionRegistry,
}

impl fmt::Debug for PersistentSshSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentSshSession")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl PersistentSshSession {
    const ID: &'static str = "bdd-ssh";

    /// Construction is offline. Opening requires explicit, validated credentials.
    pub fn new() -> io::Result<Self> {
        let options = RegistryOptions { max_sessions: 1, ..RegistryOptions::default() };
        let registry = SessionRegistry::new(options)
            .map_err(|_| io::Error::other("cannot initialize SSH session registry"))?;
        Ok(Self { registry })
    }

    /// Whether an entry exists, not proof of remote liveness.
    pub fn is_open(&self) -> bool {
        !self.registry.is_empty()
    }

    /// A snapshot of the last verified state, not a network health check.
    pub async fn is_ready(&self) -> io::Result<bool> {
        if !self.is_open() {
            return Ok(false);
        }
        let snapshot = self.registry.snapshot(Self::ID).await
            .map_err(|_| io::Error::other("cannot inspect SSH session"))?;
        Ok(snapshot.state == SessionState::Ready && !snapshot.expired)
    }

    pub async fn open(&mut self, adaptor: &SshAdaptor) -> io::Result<()> {
        if self.is_open() {
            return Err(invalid("SSH session already open; close it first"));
        }
        let auth = adaptor.authentication.to_router_auth();
        self.registry.open(
            Self::ID,
            adaptor.connection_config(),
            auth,
            adaptor.profile.driver(),
            DiscoveryOptions::default(),
        ).await.map_err(|_| io::Error::other("SSH session open or prompt discovery failed"))?;
        if adaptor.prepare {
            let prepared = self.registry.prepare(
                Self::ID, PreparationOptions::default(), CommandOptions::default(),
            ).await.is_ok_and(|report| report.accepted());
            if !prepared {
                self.close().await.map_err(|_| io::Error::other("SSH preparation and disconnect failed"))?;
                return Err(io::Error::other("SSH session preparation failed"));
            }
        }
        Ok(())
    }

    /// No implicit reconnect or fallback to a new one-shot session.
    pub async fn get_cli_output(&self, command: &str) -> io::Result<ShellOutput> {
        if !self.is_open() {
            return Err(invalid("SSH session is not open"));
        }
        let record = self.registry.execute(Self::ID, command, CommandOptions::default(), None)
            .await.map_err(|_| io::Error::other("persistent SSH command execution failed"))?;
        if !record.result.completed()
            || record.result.session_state() != SessionState::Ready
            || record.device_error.is_some()
        {
            return Err(io::Error::other("persistent SSH command rejected or incomplete"));
        }
        Ok(ShellOutput {
            stdout: record.result.output(),
            stderr: String::new(),
            exit_code: None,
        })
    }

    /// Idempotent for scenario cleanup. Returns number of removed entries.
    /// Registry removes entries before bounded disconnect; no CLI exit command.
    pub async fn close(&mut self) -> io::Result<usize> {
        let results = self.registry.shutdown().await;
        let count = results.len();
        if results.iter().any(|(_, result)| result.is_err()) {
            return Err(io::Error::other("SSH session disconnect failed"));
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ConnectConfig {
        ConnectConfig {
            host: "127.0.0.1".into(),
            port: 2222,
            username: "tester".into(),
            host_fingerprints: vec![format!("SHA256:{}", "A".repeat(43))],
            connect_timeout: Duration::from_secs(1),
            terminal: "vt100".into(),
            columns: 120,
            rows: 100,
        }
    }

    #[tokio::test]
    async fn persistent_registry_starts_closed_and_never_implicitly_connects() {
        let session = PersistentSshSession::new().unwrap();
        assert!(!session.is_open());
        assert!(!session.is_ready().await.unwrap());
        assert!(session.get_cli_output("show ip route").await.is_err());
    }

    #[tokio::test]
    async fn persistent_cleanup_is_idempotent_when_empty() {
        let mut session = PersistentSshSession::new().unwrap();
        assert_eq!(session.close().await.unwrap(), 0);
        assert_eq!(session.close().await.unwrap(), 0);
        assert!(!session.is_open());
    }

    struct TestProvider { calls: std::sync::atomic::AtomicUsize, password: bool }
    impl CredentialProvider for TestProvider {
        fn resolve<'a>(&'a self, _: &'a crate::inventory::CredentialRef) -> crate::credentials::CredentialFuture<'a> {
            Box::pin(async move {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if self.password {
                    crate::credentials::Credentials::password("mock-user".into(), "fixture-secret".into())
                } else {
                    crate::credentials::Credentials::private_key("mock-user".into(), PathBuf::from("nonexistent-key"))
                }
            })
        }
    }

    #[tokio::test]
    async fn inventory_bridge_maps_config_and_auth_without_connecting() {
        let inventory = crate::inventory::Inventory::from_yaml(include_str!("../../inventory/lab.example.yml")).unwrap();
        for (alias, password, expected_port, expected_profile) in [
            ("zebra-rs", true, 2222, SshProfile::ZebraRs),
            ("linux", false, 22, SshProfile::Linux),
        ] {
            let provider = TestProvider { calls: std::sync::atomic::AtomicUsize::new(0), password };
            let adaptor = SshAdaptor::from_inventory(inventory.resolve(alias).unwrap(), &provider).await.unwrap();
            assert_eq!(provider.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
            assert_eq!(adaptor.config.port, expected_port);
            assert_eq!(adaptor.config.username, "mock-user");
            assert_eq!(adaptor.profile, expected_profile);
            assert_eq!(adaptor.config.connect_timeout, Duration::from_secs(10));
            match adaptor.authentication.to_router_auth() {
                router_connect_rs::AuthMethod::Password(value) => { assert!(password); assert_eq!(value, "fixture-secret"); },
                router_connect_rs::AuthMethod::PrivateKey { path, passphrase } => {
                    assert!(!password); assert_eq!(path, PathBuf::from("nonexistent-key")); assert!(passphrase.is_none());
                }
            }
            let debug = format!("{adaptor:?}");
            assert!(!debug.contains("fixture-secret") && !debug.contains("mock-user") && !debug.contains("nonexistent-key"));
        }
    }

    #[tokio::test]
    async fn ios_inventory_uses_ios_driver_and_optional_preparation() {
        let inventory = crate::inventory::Inventory::from_yaml(include_str!("../../inventory/ios.example.yml")).unwrap();
        let host = inventory.resolve("R1").unwrap();
        let provider = TestProvider { calls: std::sync::atomic::AtomicUsize::new(0), password: true };
        let adaptor = SshAdaptor::from_inventory(host, &provider).await.unwrap();
        assert_eq!(adaptor.profile, SshProfile::Ios);
        assert!(adaptor.prepare);
        assert_eq!(adaptor.profile.driver().name(), "ios");
        assert!(adaptor.profile.driver().command_error("% Invalid input detected at '^' marker.").is_some());
        assert!(adaptor.profile.driver().command_error("Cisco IOS Software, Version 26.02.1").is_none());
        let mut host = host.clone();
        host.prepare = false;
        let adaptor = SshAdaptor::from_inventory(&host, &provider).await.unwrap();
        assert!(!adaptor.prepare);
    }

    #[tokio::test]
    async fn invalid_inventory_fingerprint_does_not_request_credentials() {
        let inventory = crate::inventory::Inventory::from_yaml(include_str!("../../inventory/lab.example.yml")).unwrap();
        let mut host = inventory.resolve("zebra-rs").unwrap().clone();
        host.host_fingerprint = "unverified".into();
        let provider = TestProvider { calls: std::sync::atomic::AtomicUsize::new(0), password: true };
        assert!(SshAdaptor::from_inventory(&host, &provider).await.is_err());
        assert_eq!(provider.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn valid_configuration_does_not_connect_or_load_key() {
        let adaptor = SshAdaptor::new(config(), "not-a-real-key".into(), SshProfile::ZebraRs);
        assert!(adaptor.is_ok());
    }

    #[test]
    fn rejects_missing_or_invalid_host_fingerprint() {
        let mut cfg = config();
        cfg.host_fingerprints.clear();
        assert!(SshAdaptor::new(cfg, "key".into(), SshProfile::Linux).is_err());
        let mut cfg = config();
        cfg.host_fingerprints = vec!["unverified".into()];
        assert!(SshAdaptor::new(cfg, "key".into(), SshProfile::Linux).is_err());
    }

    #[test]
    fn rejects_invalid_port_empty_key_and_unknown_profile() {
        let mut cfg = config();
        cfg.port = 0;
        assert!(SshAdaptor::new(cfg, "key".into(), SshProfile::Linux).is_err());
        assert!(SshAdaptor::new(config(), PathBuf::new(), SshProfile::Linux).is_err());
        assert_eq!(SshProfile::parse("linux").unwrap(), SshProfile::Linux);
        assert_eq!(SshProfile::parse("zebra-rs").unwrap(), SshProfile::ZebraRs);
        assert_eq!(SshProfile::parse("ios").unwrap(), SshProfile::Ios);
        assert!(SshProfile::parse("sonic").is_err());
    }
}

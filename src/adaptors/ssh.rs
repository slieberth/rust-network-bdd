//! One authenticated interactive SSH session per command. Persistent reuse is
//! intentionally deferred until the initial adapter has been lab-qualified.

use std::{fmt, io, path::PathBuf, time::Duration};

use router_connect_rs::{
    AuthMethod, BatchCancellation, ConnectConfig, SessionJob, SessionManager,
    SessionPlan, VendorDriver, vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver},
};

use super::local_shell::ShellOutput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshProfile {
    Linux,
    ZebraRs,
}

impl SshProfile {
    pub fn parse(name: &str) -> io::Result<Self> {
        match name {
            "linux" => Ok(Self::Linux),
            "zebra-rs" => Ok(Self::ZebraRs),
            _ => Err(invalid("unsupported SSH profile (use linux or zebra-rs)")),
        }
    }

    fn driver(self) -> &'static dyn VendorDriver {
        match self {
            Self::Linux => &LinuxDriver,
            Self::ZebraRs => &ZebraRsDriver,
        }
    }
}

pub struct SshAdaptor {
    config: ConnectConfig,
    key_path: PathBuf,
    profile: SshProfile,
}

// Do not expose host details or key paths via Cucumber's Debug output.
impl fmt::Debug for SshAdaptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshAdaptor")
            .field("profile", &self.profile)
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
        Ok(Self { config, key_path, profile })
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
        let auth = AuthMethod::PrivateKey {
            path: self.key_path.clone(),
            passphrase: None,
        };
        let plan = SessionPlan::new(self.profile.driver(), vec![command.to_owned()]);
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
        assert!(SshProfile::parse("sonic").is_err());
    }
}

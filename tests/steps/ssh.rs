use cucumber::{given, when, then};
use crate::TestWorld;
use bdd_hello_world::adaptors::ssh::{PersistentSshSession, SshAdaptor, SshProfile};
use bdd_hello_world::{credentials::{CredentialProviders, EnvironmentCredentialProvider, VaultCredentialProvider, VaultrsBackend}, inventory::{CredentialRef, Inventory}};

pub(super) fn ensure_no_open_session(world: &TestWorld) {
    assert!(
        !world.persistent_ssh.as_ref().is_some_and(PersistentSshSession::is_open),
        "Close the current SSH connection before selecting another adaptor"
    );
}

/// Inventory is explicitly selected by a Given step or BDD_SSH_INVENTORY.
/// Legacy environment-only behavior remains when neither is selected.
pub(super) async fn configured_adaptor(world: &TestWorld, name: &str) -> std::io::Result<SshAdaptor> {
    if std::env::var("BDD_SSH_LIVE").as_deref() != Ok("1") {
        return Err(std::io::Error::other("SSH live opt-in required: BDD_SSH_LIVE=1"));
    }
    let selected = if world.inventory.is_none() {
        std::env::var_os("BDD_SSH_INVENTORY").map(Inventory::from_file).transpose()
            .map_err(std::io::Error::other)?
    } else {
        None
    };
    if let Some(inventory) = world.inventory.as_ref().or(selected.as_ref()) {
        let host = inventory.resolve(name).map_err(std::io::Error::other)?;
        let environment = EnvironmentCredentialProvider;
        // Only the explicitly selected provider may read environment/token data.
        let vault = if matches!(&host.credentials, CredentialRef::Vault { .. }) {
            Some(VaultCredentialProvider::new(VaultrsBackend::from_env().map_err(std::io::Error::other)?))
        } else { None };
        let providers = CredentialProviders::new(&environment,
            vault.as_ref().map(|p| p as &dyn bdd_hello_world::credentials::CredentialProvider));
        SshAdaptor::from_inventory(host, &providers).await
    } else {
        SshAdaptor::from_env(SshProfile::parse(name)?)
    }
}

#[given(expr = "an SSH connection to {string}")]
async fn open_connection(world: &mut TestWorld, profile: String) {
    ensure_no_open_session(world);
    super::rest::clear_rest(world);
    let adaptor = configured_adaptor(world, &profile).await.expect("Invalid SSH configuration or credentials");
    let mut session = PersistentSshSession::new().expect("Cannot initialize SSH registry");
    session.open(&adaptor).await.expect("Cannot open SSH connection");
    world.local_shell = None;
    world.ssh = None;
    world.persistent_ssh = Some(session);
    world.shell_output = None;
    world.textfsm_records = None;
    world.json_document = None;
}

#[when("I close the SSH connection")]
async fn close_connection(world: &mut TestWorld) {
    let session = world.persistent_ssh.as_mut().expect("No SSH session initialized");
    assert_eq!(session.close().await.expect("Cannot close SSH connection"), 1,
        "SSH connection already closed");
    tracing::info!("SSH connection explicitly closed");
}

#[then("the SSH connection should be ready")]
async fn check_ready(world: &mut TestWorld) {
    let session = world.persistent_ssh.as_ref().expect("No SSH session initialized");
    assert!(session.is_ready().await.expect("Cannot inspect SSH connection"));
}

#[then("the SSH connection should be closed")]
async fn check_closed(world: &mut TestWorld) {
    let session = world.persistent_ssh.as_ref().expect("No SSH session initialized");
    assert!(!session.is_open());
}

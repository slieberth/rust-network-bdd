use cucumber::{given, when, then};
use crate::TestWorld;
use bdd_hello_world::adaptors::ssh::{PersistentSshSession, SshAdaptor, SshProfile};

pub(super) fn ensure_no_open_session(world: &TestWorld) {
    assert!(
        !world.persistent_ssh.as_ref().is_some_and(PersistentSshSession::is_open),
        "Close the current SSH connection before selecting another adaptor"
    );
}

#[given(expr = "an SSH connection to {string}")]
async fn open_connection(world: &mut TestWorld, profile: String) {
    ensure_no_open_session(world);
    let profile = SshProfile::parse(&profile).expect("Invalid SSH profile");
    let adaptor = SshAdaptor::from_env(profile).expect("Invalid SSH configuration");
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

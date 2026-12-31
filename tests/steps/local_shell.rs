use cucumber::{given, when, then};

use crate::TestWorld;
use bdd_hello_world::adaptors::local_shell::LocalShellAdaptor;
use bdd_hello_world::adaptors::ssh::{SshAdaptor, SshProfile};

#[given("a local shell adaptor")]
async fn create_adaptor(world: &mut TestWorld) {
    super::ssh::ensure_no_open_session(world);
    world.persistent_ssh = None;
    world.ssh = None;
    world.local_shell = Some(LocalShellAdaptor::new());
}

#[given(expr = "an SSH adaptor for {string}")]
async fn create_ssh_adaptor(world: &mut TestWorld, profile: String) {
    super::ssh::ensure_no_open_session(world);
    world.persistent_ssh = None;
    let profile = SshProfile::parse(&profile).expect("Invalid SSH profile");
    let adaptor = SshAdaptor::from_env(profile).expect("Invalid SSH configuration");
    world.local_shell = None;
    world.ssh = Some(adaptor);
}

#[when(expr = "I execute command {string}")]
async fn execute_command(
    world: &mut TestWorld,
    command: String,
) {
    world.shell_output = None;
    world.textfsm_records = None;
    world.json_document = None;

    let output = match (&world.local_shell, &world.ssh, &world.persistent_ssh) {
        (Some(adaptor), None, None) => adaptor.get_cli_output(&command).await,
        (None, Some(adaptor), None) => adaptor.get_cli_output(&command).await,
        (None, None, Some(session)) => session.get_cli_output(&command).await,
        _ => panic!("Select exactly one command adaptor"),
    }.expect("Command execution failed");

    tracing::info!(
        "\nCOMMAND:\n{}\n\nSTDOUT:\n{}\n\nSTDERR:\n{}\n\nEXIT CODE:\n{:?}",
        command,
        output.stdout,
        output.stderr,
        output.exit_code
    );

    world.shell_output = Some(output);
}

#[then(expr = "stdout should be {string}")]
async fn check_stdout(
    world: &mut TestWorld,
    expected: String,
) {
    let output = world.shell_output
        .as_ref()
        .expect("No command output");

    assert_eq!(output.stdout.trim_end(), expected);
}

#[then(expr = "stderr should be {string}")]
async fn check_stderr(
    world: &mut TestWorld,
    expected: String,
) {
    let output = world.shell_output
        .as_ref()
        .expect("No command output");

    assert_eq!(output.stderr.trim_end(), expected);
}

#[then(expr = "the exit code should be {int}")]
async fn check_exit_code(
    world: &mut TestWorld,
    expected: i32,
) {
    let output = world.shell_output
        .as_ref()
        .expect("No command output");

    assert_eq!(output.exit_code, Some(expected));
}

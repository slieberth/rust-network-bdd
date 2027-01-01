use cucumber::{given, when, then};

use crate::TestWorld;
use bdd_hello_world::adaptors::local_shell::LocalShellAdaptor;

#[given("a local shell adaptor")]
async fn create_adaptor(world: &mut TestWorld) {
    super::ssh::ensure_no_open_session(world);
    super::rest::clear_rest(world);
    world.persistent_ssh = None;
    world.ssh = None;
    world.local_shell = Some(LocalShellAdaptor::new());
    world.shell_output = None;
    world.textfsm_records = None;
    world.json_document = None;
}

#[given(expr = "an SSH adaptor for {string}")]
async fn create_ssh_adaptor(world: &mut TestWorld, profile: String) {
    super::ssh::ensure_no_open_session(world);
    super::rest::clear_rest(world);
    world.persistent_ssh = None;
    let adaptor = super::ssh::configured_adaptor(world, &profile).await.expect("Invalid SSH configuration or credentials");
    world.local_shell = None;
    world.ssh = Some(adaptor);
    world.shell_output = None;
    world.textfsm_records = None;
    world.json_document = None;
}

#[when(expr = "I execute command {string}")]
async fn execute_command(
    world: &mut TestWorld,
    command: String,
) {
    let command = world.resolve_runtime(&command).expect("Command variable resolution failed");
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

    let expected = world.resolve_runtime(&expected).expect("Expected value resolution failed");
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

    let expected = world.resolve_runtime(&expected).expect("Expected value resolution failed");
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

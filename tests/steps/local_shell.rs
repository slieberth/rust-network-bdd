use cucumber::{given, when, then};

use crate::TestWorld;
use bdd_hello_world::adaptors::local_shell::LocalShellAdaptor;

#[given("a local shell adaptor")]
async fn create_adaptor(world: &mut TestWorld) {
    world.local_shell = Some(LocalShellAdaptor::new());
}

#[when(expr = "I execute command {string}")]
async fn execute_command(
    world: &mut TestWorld,
    command: String,
) {
    let adaptor = world
        .local_shell
        .as_ref()
        .expect("LocalShell adaptor not initialized");

    let output = adaptor
        .get_cli_output(&command)
        .await
        .expect("Command execution failed");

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

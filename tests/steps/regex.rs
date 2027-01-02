use cucumber::then;

use crate::TestWorld;

use network_bdd_rs::analyzers::regex::RegexAnalyzer;


#[then(expr = "stdout should match {string}")]
async fn stdout_matches(
    world: &mut TestWorld,
    pattern: String,
) {
    let output = world
        .shell_output
        .as_ref()
        .expect("No command output available");

    let matched = RegexAnalyzer::is_match(
        &pattern,
        &output.stdout,
    )
    .expect("Invalid regular expression");

    assert!(
        matched,
        "Pattern '{}' not found in output:\n{}",
        pattern,
        output.stdout
    );
}


#[then(expr = "stdout should not match {string}")]
async fn stdout_does_not_match(
    world: &mut TestWorld,
    pattern: String,
) {
    let output = world
        .shell_output
        .as_ref()
        .expect("No command output available");

    let matched = RegexAnalyzer::is_match(
        &pattern,
        &output.stdout,
    )
    .expect("Invalid regular expression");

    assert!(
        !matched,
        "Unexpected pattern '{}' found in output:\n{}",
        pattern,
        output.stdout
    );
}
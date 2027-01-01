use cucumber::{when, then};
use std::fs;

use crate::TestWorld;

use bdd_hello_world::analyzers::textfsm::TextFsmAnalyzer;


#[when(expr = "I parse stdout using TextFSM template {string}")]
async fn parse_textfsm(
    world: &mut TestWorld,
    template_path: String,
) {
    let output = world
        .shell_output
        .as_ref()
        .expect("No command output available");

    let template = fs::read_to_string(&template_path)
        .expect("Cannot read TextFSM template");

    let records = TextFsmAnalyzer::parse(
        &template,
        &output.stdout,
    )
    .expect("TextFSM parsing failed");

    let json_result =
        crate::reporting::textfsm_records_to_json(&records);

    tracing::info!(
        "\nTEXTFSM_JSON_BEGIN\n{}\nTEXTFSM_JSON_END",
        serde_json::to_string_pretty(&json_result).unwrap()
    );

    world.textfsm_records = Some(records);
}


#[then(expr = "TextFSM should contain {int} records")]
async fn check_record_count(
    world: &mut TestWorld,
    expected: usize,
) {
    let records = world
        .textfsm_records
        .as_ref()
        .expect("No TextFSM results available");

    assert_eq!(records.len(), expected);
}


#[then(expr = "TextFSM record {int} field {string} should be {string}")]
async fn check_record_field(
    world: &mut TestWorld,
    index: usize,
    field: String,
    expected: String,
) {
    let records = world
        .textfsm_records
        .as_ref()
        .expect("No TextFSM results available");

    let record = records
        .get(index)
        .expect("TextFSM record not found");

    let actual = record
        .get(&field)
        .expect("TextFSM field not found");

    let expected = world.resolve_runtime(&expected).expect("Expected value resolution failed");
    assert_eq!(actual.as_string(), expected);
} 
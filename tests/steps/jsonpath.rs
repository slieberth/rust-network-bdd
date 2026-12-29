use cucumber::{when, then};

use crate::TestWorld;

use bdd_hello_world::analyzers::jsonpath::JsonPathAnalyzer;


#[when("I parse stdout as JSON")]
async fn parse_json(world: &mut TestWorld) {
    let output = world
        .shell_output
        .as_ref()
        .expect("No command output available");

    let document = JsonPathAnalyzer::parse(&output.stdout)
        .expect("JSON parsing failed");

    tracing::info!(
        "\nJSON_BEGIN\n{}\nJSON_END",
        serde_json::to_string_pretty(&document).unwrap()
    );

    world.json_document = Some(document);
}


#[then(expr = "JSONPath {string} should contain {int} results")]
async fn check_jsonpath_count(
    world: &mut TestWorld,
    expression: String,
    expected: usize,
) {
    let document = world
        .json_document
        .as_ref()
        .expect("No JSON document available");

    let results = JsonPathAnalyzer::query(
        document,
        &expression,
    )
    .expect("JSONPath query failed");

    tracing::info!(
        "\nJSONPath: {}\nExpected results: {}\nActual results: {}",
        expression,
        expected,
        results.len()
    );

    assert_eq!(
        results.len(),
        expected,
        "Unexpected JSONPath result count"
    );
}
use crate::TestWorld;
use bdd_hello_world::analyzers::jsonpath::JsonPathAnalyzer;
use cucumber::{given, then, when};
use serde_json::{Value, json};

#[given("runtime variable resolution is enabled")]
async fn enable(world: &mut TestWorld) {
    world.resolve_runtime_variables = true;
}

#[given(expr = "runtime variable {string} is {string}")]
async fn set_string(world: &mut TestWorld, name: String, value: String) {
    world.variables.set(&name, Value::String(value)).expect("Cannot set runtime variable");
}

#[given(expr = "runtime variable {string} is JSON {string}")]
async fn set_json(world: &mut TestWorld, name: String, value: String) {
    let value = serde_json::from_str(&value).expect("Invalid runtime scalar JSON");
    world.variables.set(&name, value).expect("Cannot set runtime variable");
}

#[when(expr = "I save stdout as runtime variable {string}")]
async fn save_stdout(world: &mut TestWorld, name: String) {
    let value = world.shell_output.as_ref().expect("No command output").stdout.trim_end().to_owned();
    world.variables.set(&name, json!(value)).expect("Cannot save stdout");
}

#[when(expr = "I save stdout regex {string} group {int} as runtime variable {string}")]
async fn save_regex(world: &mut TestWorld, pattern: String, group: usize, name: String) {
    let output = &world.shell_output.as_ref().expect("No command output").stdout;
    let regex = regex::Regex::new(&pattern).expect("Invalid capture regex");
    let mut matches = regex.captures_iter(output);
    let captures = matches.next().expect("No regex match");
    assert!(matches.next().is_none(), "Regex capture must have exactly one match");
    let value = captures.get(group).expect("Regex capture group missing").as_str().to_owned();
    world.variables.set(&name, json!(value)).expect("Cannot save regex capture");
}

#[when(expr = "I save JSONPath {string} as runtime variable {string}")]
async fn save_jsonpath(world: &mut TestWorld, path: String, name: String) {
    let document = world.json_document.as_ref().expect("Parse a JSON document first");
    let value = JsonPathAnalyzer::query_one(document, &path).expect("JSONPath capture requires exactly one result");
    world.variables.set(&name, value).expect("Cannot save JSONPath scalar");
}

#[when(expr = "I save TextFSM record {int} field {string} as runtime variable {string}")]
async fn save_textfsm(world: &mut TestWorld, index: usize, field: String, name: String) {
    let record = world.textfsm_records.as_ref().expect("No TextFSM records")
        .get(index).expect("Missing TextFSM record");
    let value = record.get(&field).expect("Missing TextFSM field").as_string();
    world.variables.set(&name, json!(value)).expect("Cannot save TextFSM field");
}

#[when(expr = "I save completed OTG flow {word} as runtime variable {string}")]
async fn save_otg(world: &mut TestWorld, field: String, name: String) {
    use bdd_hello_world::adaptors::otg::TransmitState;
    let metric = world.otg_metric.as_ref().expect("No completed OTG flow metric");
    assert_eq!(metric.transmit, TransmitState::Stopped, "OTG flow must be completed");
    let value = match field.as_str() {
        "frames_tx" => metric.frames_tx,
        "frames_rx" => metric.frames_rx,
        "lost_frames" => metric.lost_frames().expect("Invalid OTG loss counters"),
        _ => panic!("Unknown OTG field; use frames_tx, frames_rx or lost_frames"),
    };
    world.variables.set(&name, json!(value)).expect("Cannot save OTG counter");
}

#[when(expr = "I remove runtime variable {string}")]
async fn remove(world: &mut TestWorld, name: String) {
    world.variables.remove(&name).expect("Cannot remove runtime variable");
}

#[then(expr = "runtime variable {string} should equal JSON {string}")]
async fn check_json(world: &mut TestWorld, name: String, expected: String) {
    let expected: Value = serde_json::from_str(&expected).expect("Invalid expected JSON");
    let actual = world.variables.get(&name).expect("Missing runtime variable");
    assert!(actual == &expected, "Runtime variable JSON value or type mismatch");
}

#[then(expr = "runtime variable {string} should be undefined")]
async fn check_missing(world: &mut TestWorld, name: String) {
    use bdd_hello_world::variables::VariableError;
    assert!(matches!(world.variables.get(&name), Err(VariableError::Missing(_))),
        "Runtime variable is not undefined");
}

#[then(expr = "runtime template {string} should resolve to {string}")]
async fn check_resolution(world: &mut TestWorld, template: String, expected: String) {
    let actual = world.variables.resolve(&template).expect("Runtime template resolution failed");
    assert!(actual == expected, "Resolved text mismatch");
}

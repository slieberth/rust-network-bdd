use crate::TestWorld;
use bdd_hello_world::functions::FunctionDispatcher;
use cucumber::when;
use serde_json::{Value, json};

#[when(expr = "I call runtime function {string} with JSON arguments {string} into {string}")]
async fn call(world: &mut TestWorld, function: String, arguments: String, destination: String) {
    let args: Vec<Value> = serde_json::from_str(&arguments).expect("Expected JSON argument array");
    let expression = json!({"call":function,"args":args});
    FunctionDispatcher::evaluate_into(&mut world.variables, &destination, &expression)
        .expect("Runtime function failed");
}

#[when(expr = "I evaluate runtime expression {string} into {string}")]
async fn evaluate(world: &mut TestWorld, expression: String, destination: String) {
    let expression: Value = serde_json::from_str(&expression).expect("Invalid runtime expression JSON");
    FunctionDispatcher::evaluate_into(&mut world.variables, &destination, &expression)
        .expect("Runtime expression failed");
}

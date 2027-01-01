use cucumber::{then, gherkin::Step};

use crate::TestWorld;

use bdd_hello_world::analyzers::validation::ValidationAnalyzer;


#[then("the TextFSM results should satisfy")]
async fn validate_textfsm_table(
    world: &mut TestWorld,
    step: &Step,
) {
    let records = world
        .textfsm_records
        .as_ref()
        .expect("No TextFSM results available");

    let table = step.table
        .as_ref()
        .expect("Missing validation table");

    let header = table.rows.first()
        .expect("Empty validation table");

    assert_eq!(
        header.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["record", "field", "operator", "expected"],
        "Invalid validation table header"
    );

    assert!(
        table.rows.len() > 1,
        "No validations defined"
    );

    let mut passed = 0;
    let mut failed = 0;
    let mut results = Vec::new();

    for row in table.rows.iter().skip(1) {
        let result = (|| -> Result<String, String> {
            if row.len() != 4 {
                return Err("Invalid validation row".to_string());
            }

            let index = row[0]
                .parse::<usize>()
                .map_err(|_| "Invalid record index".to_string())?;

            let field = &row[1];
            let operator = &row[2];
            let expected = &world.resolve_runtime(&row[3])?;

            let record = records.get(index)
                .ok_or_else(|| {
                    format!("Record {} not found", index)
                })?;

            let actual = record.get(field)
                .ok_or_else(|| {
                    format!("Field {} not found", field)
                })?
                .as_string();

            let description = format!(
                "Record {} | {} | Actual: {} | {} | Expected: {}",
                index, field, actual, operator, expected
            );

            if ValidationAnalyzer::validate(
                &actual,
                operator,
                expected,
            )? {
                Ok(description)
            } else {
                Err(description)
            }
        })();

        match result {
            Ok(description) => {
                passed += 1;
                results.push(format!("PASS | {}", description));
            }

            Err(description) => {
                failed += 1;
                results.push(format!("FAIL | {}", description));
            }
        }
    }

    tracing::info!(
        "\nTextFSM Validation Results\n\n{}\n\nPassed: {}\nFailed: {}",
        results.join("\n"),
        passed,
        failed
    );

    assert_eq!(
        failed,
        0,
        "{} TextFSM validations failed:\n{}",
        failed,
        results.join("\n")
    );
}

#[then("the JSONPath results should satisfy")]
async fn validate_jsonpath_table(
    world: &mut TestWorld,
    step: &Step,
) {
    use bdd_hello_world::analyzers::jsonpath::JsonPathAnalyzer;

    let document = world
        .json_document
        .as_ref()
        .expect("No JSON document available");

    let table = step.table
        .as_ref()
        .expect("Missing validation table");

    let header = table.rows.first()
        .expect("Empty validation table");

    assert_eq!(
        header.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["path", "operator", "expected"],
        "Invalid JSONPath validation table header"
    );

    assert!(
        table.rows.len() > 1,
        "No validations defined"
    );

    let mut passed = 0;
    let mut failed = 0;
    let mut results = Vec::new();

    for row in table.rows.iter().skip(1) {
        let result = (|| -> Result<String, String> {
            if row.len() != 3 {
                return Err("Invalid validation row".to_string());
            }

            let expression = &row[0];
            let operator = &row[1];
            let expected = &world.resolve_runtime(&row[2])?;

            let value = JsonPathAnalyzer::query_one(
                document,
                expression,
            )?;

            let actual = match value {
                serde_json::Value::String(text) => text,

                serde_json::Value::Array(_) |
                serde_json::Value::Object(_) => {
                    return Err(format!(
                        "JSONPath '{}' returned a non-scalar value",
                        expression
                    ));
                }

                _ => value.to_string(),
            };

            let description = format!(
                "{} | Actual: {} | {} | Expected: {}",
                expression,
                actual,
                operator,
                expected
            );

            if ValidationAnalyzer::validate(
                &actual,
                operator,
                expected,
            )? {
                Ok(description)
            } else {
                Err(description)
            }
        })();

        match result {
            Ok(description) => {
                passed += 1;
                results.push(format!("PASS | {}", description));
            }

            Err(description) => {
                failed += 1;
                results.push(format!("FAIL | {}", description));
            }
        }
    }

    tracing::info!(
        "\nJSONPath Validation Results\n\n{}\n\nPassed: {}\nFailed: {}",
        results.join("\n"),
        passed,
        failed
    );

    assert_eq!(
        failed,
        0,
        "{} JSONPath validations failed:\n{}",
        failed,
        results.join("\n")
    );
}
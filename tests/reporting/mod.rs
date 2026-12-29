use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::fs;

use textfsm_rust::{ListItem, Value as TextFsmValue};

use bdd_hello_world::analyzers::textfsm::TextFsmRecord;


pub fn textfsm_records_to_json(
    records: &[TextFsmRecord],
) -> Value {
    Value::Array(
        records
            .iter()
            .map(|record| {
                let mut object = serde_json::Map::new();

                for (key, value) in record {
                    let json_value = match value {
                        TextFsmValue::Empty => Value::Null,

                        TextFsmValue::Single(text) => {
                            json!(text)
                        }

                        TextFsmValue::List(items) => {
                            Value::Array(
                                items
                                    .iter()
                                    .map(|item| match item {
                                        ListItem::String(text) => {
                                            json!(text)
                                        }
                                        ListItem::Dict(dict) => {
                                            json!(dict)
                                        }
                                    })
                                    .collect()
                            )
                        }
                    };

                    object.insert(key.clone(), json_value);
                }

                Value::Object(object)
            })
            .collect()
    )
}


pub fn prepare_allure_attachments(
    filename: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    let content = fs::read_to_string(filename)?;
    let mut report: Value = serde_json::from_str(&content)?;

    let mut count = 0;

    if let Some(features) = report.as_array_mut() {
        for feature in features {
            if let Some(elements) = feature["elements"].as_array_mut() {
                for element in elements {
                    if let Some(steps) = element["steps"].as_array_mut() {
                        for step in steps {
                            let name = step["name"]
                                .as_str()
                                .unwrap_or_default();

                            let is_cli_step =
                                name.starts_with("I execute command ");

                            let is_textfsm_step =
                                name.starts_with("I parse stdout using TextFSM");

                            if let Some(embeddings) =
                                step["embeddings"].as_array_mut()
                            {
                                for embedding in embeddings {
                                    if embedding["mime_type"].as_str()
                                        != Some("text/x.cucumber.log+plain")
                                    {
                                        continue;
                                    }

                                    if is_cli_step {
                                        embedding["mime_type"] =
                                            json!("text/plain");

                                        embedding["name"] =
                                            json!("CLI Output");

                                        count += 1;
                                    }

                                    if is_textfsm_step {
                                        let encoded = embedding["data"]
                                            .as_str()
                                            .ok_or("Missing attachment data")?;

                                        let decoded =
                                            String::from_utf8(
                                                STANDARD.decode(encoded)?
                                            )?;

                                        if let Some((_, rest)) =
                                            decoded.split_once(
                                                "TEXTFSM_JSON_BEGIN\n"
                                            )
                                        {
                                            if let Some((payload, _)) =
                                                rest.split_once(
                                                    "\nTEXTFSM_JSON_END"
                                                )
                                            {
                                                let parsed: Value =
                                                    serde_json::from_str(payload)?;

                                                let formatted =
                                                    serde_json::to_string_pretty(
                                                        &parsed
                                                    )?;

                                                embedding["data"] =
                                                    json!(
                                                        STANDARD.encode(
                                                            formatted.as_bytes()
                                                        )
                                                    );

                                                embedding["mime_type"] =
                                                    json!("application/json");

                                                embedding["name"] =
                                                    json!("TextFSM Result");

                                                count += 1;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fs::write(
        filename,
        serde_json::to_string_pretty(&report)?,
    )?;

    Ok(count)
}

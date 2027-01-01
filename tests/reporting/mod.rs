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
    filename: &std::path::Path,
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

                            let text_attachment =
                                if name.starts_with("I execute command ") {
                                    Some("CLI Output")

                                } else if name.starts_with("I wait for OTG flow ") {
                                    Some("OTG Flow Metrics")

                                } else if name.starts_with("I sample active OTG flow ") {
                                    Some("OTG Active Rate Sample")

                                } else if name.starts_with("I collect ") && name.contains(" OTG rate samples for flow ") {
                                    Some("OTG Rate Window")

                                } else if name.starts_with("I read OTG latency for completed flow ") {
                                    Some("OTG Latency Metrics")

                                } else if name.starts_with("OTG flow loss should be at most ") {
                                    Some("OTG Frame Loss Validation")

                                } else if name.starts_with("I read OTG port metrics ") {
                                    Some("OTG Port Metrics")

                                } else if name.starts_with("I send a ") && name.contains(" request to ") {
                                    Some("HTTP Request / Response")

                                } else if name == "the TextFSM results should satisfy" {
                                    Some("TextFSM Validation Results")

                                } else if name == "the JSONPath results should satisfy" {
                                    Some("JSONPath Validation Results")

                                } else {
                                    None
                                };

                            let json_attachment =
                                if name.starts_with("I parse stdout using TextFSM") {
                                    Some((
                                        "TEXTFSM_JSON_BEGIN\n",
                                        "\nTEXTFSM_JSON_END",
                                        "TextFSM Result",
                                    ))

                                } else if name == "I parse stdout as JSON" {
                                    Some((
                                        "JSON_BEGIN\n",
                                        "\nJSON_END",
                                        "JSON Result",
                                    ))

                                } else {
                                    None
                                };

                            if let Some(embeddings) =
                                step["embeddings"].as_array_mut()
                            {
                                for embedding in embeddings {
                                    if embedding["mime_type"].as_str()
                                        != Some("text/x.cucumber.log+plain")
                                    {
                                        continue;
                                    }

                                    if let Some(attachment_name) =
                                        text_attachment
                                    {
                                        embedding["mime_type"] =
                                            json!("text/plain");

                                        embedding["name"] =
                                            json!(attachment_name);

                                        count += 1;

                                        continue;
                                    }

                                    if let Some((begin, end, attachment_name)) =
                                        json_attachment
                                    {
                                        let encoded = embedding["data"]
                                            .as_str()
                                            .ok_or("Missing attachment data")?;

                                        let decoded =
                                            String::from_utf8(
                                                STANDARD.decode(encoded)?
                                            )?;

                                        if let Some((_, rest)) =
                                            decoded.split_once(begin)
                                        {
                                            if let Some((payload, _)) =
                                                rest.split_once(end)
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
                                                    json!(attachment_name);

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
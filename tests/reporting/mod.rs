use serde_json::{json, Value};
use std::fs;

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
                            let is_cli_step = step["name"]
                                .as_str()
                                .is_some_and(|name| {
                                    name.starts_with("I execute command ")
                                });

                            if !is_cli_step {
                                continue;
                            }

                            if let Some(embeddings) =
                                step["embeddings"].as_array_mut()
                            {
                                for embedding in embeddings {
                                    if embedding["mime_type"].as_str()
                                        == Some("text/x.cucumber.log+plain")
                                    {
                                        embedding["mime_type"] =
                                            json!("text/plain");

                                        embedding["name"] =
                                            json!("CLI Output");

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

    fs::write(
        filename,
        serde_json::to_string_pretty(&report)?,
    )?;

    Ok(count)
}
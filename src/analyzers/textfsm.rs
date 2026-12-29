use std::collections::BTreeMap;
use textfsm_rust::{Template, Value};

pub type TextFsmRecord = BTreeMap<String, Value>;

pub struct TextFsmAnalyzer;

impl TextFsmAnalyzer {
    pub fn parse(
        template_content: &str,
        output: &str,
    ) -> Result<Vec<TextFsmRecord>, Box<dyn std::error::Error>> {
        let template = Template::parse_str(template_content)?;

        let headers: Vec<String> = template
            .header()
            .into_iter()
            .map(str::to_string)
            .collect();

        let mut parser = template.parser();
        let rows = parser.parse_text(output)?;

        let records = rows
            .into_iter()
            .map(|row| {
                headers
                    .iter()
                    .cloned()
                    .zip(row)
                    .collect()
            })
            .collect();

        Ok(records)
    }
}
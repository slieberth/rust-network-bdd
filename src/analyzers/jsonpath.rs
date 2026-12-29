use serde_json::Value;
use serde_json_path::JsonPath;

pub struct JsonPathAnalyzer;

impl JsonPathAnalyzer {
    pub fn parse(input: &str) -> Result<Value, String> {
        serde_json::from_str(input)
            .map_err(|error| error.to_string())
    }

    pub fn query(
        document: &Value,
        expression: &str,
    ) -> Result<Vec<Value>, String> {

        let path = JsonPath::parse(expression)
            .map_err(|error| error.to_string())?;

        let results = path.query(document);

        Ok(results.all().into_iter().cloned().collect())
    }

    pub fn query_one(
        document: &Value,
        expression: &str,
    ) -> Result<Value, String> {

        let results = Self::query(document, expression)?;

        if results.len() != 1 {
            return Err(format!(
                "JSONPath '{}' expected exactly one result, found {}",
                expression,
                results.len()
            ));
        }

        Ok(results.into_iter().next().unwrap())
    }
}
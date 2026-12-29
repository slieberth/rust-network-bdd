use super::regex::RegexAnalyzer;

pub struct ValidationAnalyzer;

impl ValidationAnalyzer {
    pub fn validate(
        actual: &str,
        operator: &str,
        expected: &str,
    ) -> Result<bool, String> {
        match operator {
            "equals" => Ok(actual == expected),

            "not equals" => Ok(actual != expected),

            "matches" => {
                RegexAnalyzer::is_match(expected, actual)
                    .map_err(|e| e.to_string())
            }

            "not match" => {
                RegexAnalyzer::is_match(expected, actual)
                    .map(|matched| !matched)
                    .map_err(|e| e.to_string())
            }

            "greater" |
            "greater or equal" |
            "less" |
            "less or equal" => {
                let left = actual.parse::<i128>()
                    .map_err(|_| {
                        format!("Invalid integer: {}", actual)
                    })?;

                let right = expected.parse::<i128>()
                    .map_err(|_| {
                        format!("Invalid integer: {}", expected)
                    })?;

                Ok(match operator {
                    "greater" => left > right,
                    "greater or equal" => left >= right,
                    "less" => left < right,
                    "less or equal" => left <= right,
                    _ => unreachable!(),
                })
            }

            _ => Err(
                format!("Unsupported operator: {}", operator)
            ),
        }
    }
}
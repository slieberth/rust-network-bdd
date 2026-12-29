use regex::Regex;

pub struct RegexAnalyzer;

impl RegexAnalyzer {
    /// Check whether the output matches a regular expression.
    pub fn is_match(
        pattern: &str,
        output: &str,
    ) -> Result<bool, regex::Error> {
        let re = Regex::new(pattern)?;
        Ok(re.is_match(output))
    }

    /// Extract all matching elements from the output.
    pub fn find_all(
        pattern: &str,
        output: &str,
    ) -> Result<Vec<String>, regex::Error> {
        let re = Regex::new(pattern)?;

        Ok(re
            .find_iter(output)
            .map(|m| m.as_str().to_string())
            .collect())
    }

    /// Extract capture groups from the first match.
    pub fn captures(
        pattern: &str,
        output: &str,
    ) -> Result<Vec<Option<String>>, regex::Error> {
        let re = Regex::new(pattern)?;

        Ok(match re.captures(output) {
            Some(caps) => caps
                .iter()
                .skip(1)
                .map(|m| m.map(|v| v.as_str().to_string()))
                .collect(),
            None => Vec::new(),
        })
    }
}
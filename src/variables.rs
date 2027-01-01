//! Scenario-local scalar values and deterministic, opt-in interpolation.

use serde_json::Value;
use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableError {
    InvalidName,
    Missing(String),
    NonScalar,
    UnclosedPlaceholder,
}

impl fmt::Display for VariableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName => f.write_str("Invalid runtime variable name"),
            Self::Missing(name) => write!(f, "Undefined runtime variable: {name}"),
            Self::NonScalar => f.write_str("Runtime variables must be JSON scalars"),
            Self::UnclosedPlaceholder => f.write_str("Unclosed runtime variable placeholder"),
        }
    }
}

impl std::error::Error for VariableError {}

#[derive(Default)]
pub struct VariableStore {
    values: BTreeMap<String, Value>,
}

// Cucumber may print the World on failure. Never include stored values here.
impl fmt::Debug for VariableStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VariableStore")
            .field("count", &self.values.len())
            .finish()
    }
}

fn validate_name(name: &str) -> Result<(), VariableError> {
    let mut chars = name.bytes();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(VariableError::InvalidName);
    }
    Ok(())
}

impl VariableStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set or replace a scalar. On error the previous value is preserved.
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), VariableError> {
        validate_name(name)?;
        if value.is_array() || value.is_object() {
            return Err(VariableError::NonScalar);
        }
        self.values.insert(name.to_owned(), value);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<&Value, VariableError> {
        validate_name(name)?;
        self.values.get(name).ok_or_else(|| VariableError::Missing(name.to_owned()))
    }

    pub fn remove(&mut self, name: &str) -> Result<(), VariableError> {
        validate_name(name)?;
        self.values.remove(name).map(|_| ()).ok_or_else(|| VariableError::Missing(name.to_owned()))
    }

    /// Resolve placeholders once. Inserted values are never interpreted again.
    /// Escape a literal placeholder opener with an additional dollar.
    pub fn resolve(&self, template: &str) -> Result<String, VariableError> {
        let mut output = String::new();
        let mut rest = template;
        while let Some(index) = rest.find('$') {
            output.push_str(&rest[..index]);
            rest = &rest[index..];
            if let Some(tail) = rest.strip_prefix("$${") {
                output.push_str("${");
                rest = tail;
            } else if let Some(tail) = rest.strip_prefix("${") {
                let (name, remaining) = tail.split_once('}').ok_or(VariableError::UnclosedPlaceholder)?;
                match self.get(name)? {
                    Value::String(value) => output.push_str(value),
                    value => output.push_str(&value.to_string()),
                }
                rest = remaining;
            } else {
                output.push('$');
                rest = &rest[1..];
            }
        }
        output.push_str(rest);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_multiple_and_repeated_values_without_losing_integer_precision() {
        let mut store = VariableStore::new();
        store.set("peer", json!("192.0.2.1")).unwrap();
        store.set("counter", json!(u64::MAX)).unwrap();
        assert_eq!(store.resolve("peer=${peer}, count=${counter}, ${peer}").unwrap(),
            "peer=192.0.2.1, count=18446744073709551615, 192.0.2.1");
        assert_eq!(store.get("counter").unwrap().as_u64(), Some(u64::MAX));
    }

    #[test]
    fn scalar_types_and_empty_strings() {
        let mut store = VariableStore::new();
        for (name, value) in [("bool", json!(true)), ("null", Value::Null), ("empty", json!("")), ("decimal", json!(1.25))] {
            store.set(name, value).unwrap();
        }
        assert_eq!(store.resolve("${bool}/${null}/${empty}/${decimal}").unwrap(), "true/null//1.25");
    }

    #[test]
    fn no_recursive_expansion_and_literal_escape() {
        let mut store = VariableStore::new();
        store.set("value", json!("${unknown}")).unwrap();
        assert_eq!(store.resolve("ä ${value} $${missing} $HOME $$").unwrap(), "ä ${unknown} ${missing} $HOME $$");
    }

    #[test]
    fn rejects_missing_and_malformed_placeholders() {
        let store = VariableStore::new();
        assert_eq!(store.resolve("prefix ${missing}"), Err(VariableError::Missing("missing".into())));
        assert_eq!(store.resolve("${"), Err(VariableError::UnclosedPlaceholder));
        for invalid in ["${}", "${ bad}", "${1a}", "${a.b}", "${a${b}}"] {
            assert_eq!(store.resolve(invalid), Err(VariableError::InvalidName));
        }
    }

    #[test]
    fn validates_names_for_every_operation() {
        let mut store = VariableStore::new();
        for invalid in ["", "a-b", "a.b", "1a", "ä"] {
            assert_eq!(store.set(invalid, json!(1)), Err(VariableError::InvalidName));
            assert_eq!(store.get(invalid), Err(VariableError::InvalidName));
            assert_eq!(store.remove(invalid), Err(VariableError::InvalidName));
        }
        store.set("_peer1", json!("ok")).unwrap();
        assert_eq!(store.resolve("${_peer1}").unwrap(), "ok");
    }

    #[test]
    fn overwrite_remove_and_reject_composites_atomically() {
        let mut store = VariableStore::new();
        store.set("n", json!(1)).unwrap();
        assert_eq!(store.set("n", json!([2])), Err(VariableError::NonScalar));
        assert_eq!(store.set("n", json!({"a": 2})), Err(VariableError::NonScalar));
        assert_eq!(store.get("n").unwrap(), &json!(1));
        store.set("n", json!(2)).unwrap();
        assert_eq!(store.get("n").unwrap(), &json!(2));
        store.remove("n").unwrap();
        assert_eq!(store.get("n"), Err(VariableError::Missing("n".into())));
    }

    #[test]
    fn independent_stores_and_value_free_debug() {
        let mut a = VariableStore::new();
        let b = VariableStore::new();
        a.set("key", json!("never-print-this-value")).unwrap();
        assert!(b.get("key").is_err());
        assert!(!format!("{a:?}").contains("never-print-this-value"));
        assert_eq!(b.resolve("plain").unwrap(), "plain");
    }
}

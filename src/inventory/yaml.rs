use super::{InventoryError, model::Document};
use serde::{Deserialize, Deserializer, de::{self, MapAccess, Visitor}};
use std::{collections::BTreeMap, fmt, marker::PhantomData};

pub(super) const MAX_BYTES: usize = 1024 * 1024;

// Unlike ordinary map deserialization, duplicate host/group keys are errors.
pub(super) fn unique_map<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Unique<V>(PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a mapping with unique string keys")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = access.next_entry::<String, V>()? {
                if result.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate inventory key"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Unique(PhantomData))
}

pub(super) fn parse(input: &str) -> Result<Document, InventoryError> {
    if input.len() > MAX_BYTES {
        return Err(InventoryError::TooLarge);
    }
    serde_yaml_ng::from_str(input).map_err(|error| {
        // Do not include arbitrary YAML values in errors/reports.
        let (line, column) = error.location().map_or((0, 0), |loc| (loc.line(), loc.column()));
        InventoryError::InvalidYaml { line, column }
    })
}

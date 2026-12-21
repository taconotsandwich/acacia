use std::fs;
use std::path::Path;

use toml::de::DeTable;

use crate::AssetRegistryError;

pub fn read_type_header(path: &Path) -> Result<String, AssetRegistryError> {
    let contents = fs::read_to_string(path)?;
    let document = DeTable::parse(&contents).map_err(AssetRegistryError::from_toml_de)?;
    type_header(document.get_ref()).map(str::to_owned)
}

pub fn type_header<'a>(document: &'a DeTable<'_>) -> Result<&'a str, AssetRegistryError> {
    document
        .get("type")
        .and_then(|value| value.get_ref().as_str())
        .filter(|type_name| !type_name.is_empty())
        .ok_or_else(|| {
            AssetRegistryError::Import(".acaciadata envelope requires a nonempty top-level string `type`".to_string())
        })
}

#[cfg(test)]
#[path = "tests/acaciadata/mod.rs"]
mod tests;

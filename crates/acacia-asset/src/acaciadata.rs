use std::fs;
use std::path::Path;

use crate::AssetRegistryError;

pub fn read_type_header(path: &Path) -> Result<String, AssetRegistryError> {
    let contents = fs::read_to_string(path)?;
    parse_type_header(&contents)
}

pub fn parse_type_header(contents: &str) -> Result<String, AssetRegistryError> {
    let document: toml::Table = toml::from_str(contents)?;
    document
        .get("type")
        .and_then(toml::Value::as_str)
        .filter(|type_name| !type_name.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            AssetRegistryError::Import(
                ".acaciadata envelope requires a nonempty top-level string `type`".to_string(),
            )
        })
}

#[cfg(test)]
#[path = "tests/acaciadata/mod.rs"]
mod tests;

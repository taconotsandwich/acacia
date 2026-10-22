use std::path::Path;

use acacia_asset::AssetRegistryError;
use acacia_binary::{Table, Value};

pub(super) fn references(source: &Path) -> Result<Vec<String>, AssetRegistryError> {
    let text = std::fs::read_to_string(source)?;
    let value: Value = toml::from_str(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse '{}': {error}", source.display()))
    })?;
    let mut references = Vec::new();
    if let Some(fill) = value.get("fill") {
        let fill = fill
            .as_table()
            .ok_or_else(|| invalid(source, "fill must be a table"))?;
        reference(fill, "texture", source, &mut references)?;
        reference(fill, "normal_map", source, &mut references)?;
    }
    for range in tables(&value, "angle_ranges", source)? {
        if let Some(sprites) = range.get("sprites") {
            let sprites = sprites
                .as_array()
                .ok_or_else(|| invalid(source, "sprites must be an array"))?;
            for sprite in sprites {
                references.push(string(sprite, source)?);
            }
        }
    }
    for corner in tables(&value, "corners", source)? {
        reference(corner, "sprite", source, &mut references)?;
    }
    Ok(references)
}

fn tables<'a>(
    value: &'a Value,
    key: &str,
    source: &Path,
) -> Result<Vec<&'a Table>, AssetRegistryError> {
    let Some(values) = value.get(key) else {
        return Ok(Vec::new());
    };
    let values = values
        .as_array()
        .ok_or_else(|| invalid(source, &format!("{key} must be an array")))?;
    values
        .iter()
        .map(|value| {
            value
                .as_table()
                .ok_or_else(|| invalid(source, &format!("{key} must contain tables")))
        })
        .collect()
}

fn reference(
    table: &Table,
    key: &str,
    source: &Path,
    references: &mut Vec<String>,
) -> Result<(), AssetRegistryError> {
    if let Some(value) = table.get(key) {
        references.push(string(value, source)?);
    }
    Ok(())
}

fn string(value: &Value, source: &Path) -> Result<String, AssetRegistryError> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| invalid(source, "asset references must be strings"))
}

fn invalid(source: &Path, message: &str) -> AssetRegistryError {
    AssetRegistryError::Import(format!(
        "invalid shape profile '{}': {message}",
        source.display()
    ))
}

use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

use crate::source::AcaciaDataSource;

pub fn bake_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    write_typed_acaciadata(ctx, type_name, source.deserialize()?)
}

pub fn write_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    value: acacia_binary::Value,
) -> Result<ImportResult, AssetRegistryError> {
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    let output = write_typed_acaciadata_output(ctx, ctx.asset_id(), None, type_name, value, dependencies)?;
    Ok(ImportResult { outputs: vec![output] })
}

/// Validates that `value` contains only finite numbers, encodes it as `AVAL`
/// bytes and writes it for `asset_id` through [`write_output`]. The output
/// references every asset id the value names, at any depth, other than
/// `asset_id` and `dependencies`: what the `AssetRef` fields of a data asset
/// hold. The value has no schema, so every string that reads as an asset id
/// counts, whether or not an asset has it.
pub fn write_typed_acaciadata_output(
    ctx: &ImportExecuteRequest,
    asset_id: acacia_core::AssetId,
    subasset: Option<String>,
    type_name: String,
    value: acacia_binary::Value,
    dependencies: Vec<acacia_core::AssetId>,
) -> Result<acacia_asset::ImportOutput, AssetRegistryError> {
    require_finite_numbers(&value, "", ctx.source_path())?;
    let bytes = acacia_binary::binary_value::encode(&value)
        .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", ctx.source_path())))?;
    let mut references = Vec::new();
    acacia_node::collect_value_asset_ids(&value, &mut references);
    references.retain(|id| *id != asset_id && !dependencies.contains(id));
    references.sort_by_key(acacia_core::AssetId::value);
    references.dedup();
    let mut output = write_output(ctx, asset_id, subasset, type_name, &bytes, dependencies)?;
    output.references = references;
    Ok(output)
}

/// TOML spells `nan` and `inf`, which no runtime reader accepts; reject them
/// here and name the key that holds one.
fn require_finite_numbers(
    value: &acacia_binary::Value,
    path: &str,
    source_path: &str,
) -> Result<(), AssetRegistryError> {
    match value {
        acacia_binary::Value::Float(number) if !number.is_finite() => Err(AssetRegistryError::Import(format!(
            "{source_path} `{path}` must be a finite number, got {number}"
        ))),
        acacia_binary::Value::Array(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(index, item)| require_finite_numbers(item, &format!("{path}[{index}]"), source_path)),
        acacia_binary::Value::Table(table) => table.iter().try_for_each(|(key, item)| {
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            require_finite_numbers(item, &path, source_path)
        }),
        _ => Ok(()),
    }
}

/// Write `bytes` for `asset_id` to `ctx.output_path(asset_id)` (creating any
/// missing parent directories) and return its [`acacia_asset::ImportOutput`].
pub fn write_output(
    ctx: &ImportExecuteRequest,
    asset_id: acacia_core::AssetId,
    subasset: Option<String>,
    type_name: impl Into<String>,
    bytes: &[u8],
    dependencies: Vec<acacia_core::AssetId>,
) -> Result<acacia_asset::ImportOutput, AssetRegistryError> {
    let output_path = ctx.output_path(asset_id);
    let output_dir = Path::new(&output_path)
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("acaciadata cache path has no parent".to_string()))?;
    if !output_dir.as_os_str().is_empty() {
        fs::create_dir_all(output_dir)?;
    }
    fs::write(&output_path, bytes)?;
    Ok(acacia_asset::ImportOutput {
        asset_id,
        subasset,
        type_name: type_name.into(),
        output_path,
        dependencies,
        references: Vec::new(),
    })
}

pub fn write_payload(
    ctx: &ImportExecuteRequest,
    type_name: String,
    bytes: &[u8],
) -> Result<ImportResult, AssetRegistryError> {
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(ctx, &type_name, bytes, dependencies)
}

pub fn write_single_output(
    ctx: &ImportExecuteRequest,
    type_name: &str,
    bytes: &[u8],
    dependencies: Vec<acacia_core::AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let output = write_output(ctx, ctx.asset_id(), None, type_name, bytes, dependencies)?;
    Ok(ImportResult { outputs: vec![output] })
}

#[cfg(test)]
#[path = "tests/typed/mod.rs"]
mod tests;

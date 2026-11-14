use super::*;

pub(super) fn bake_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    write_typed_acaciadata(ctx, type_name, source.deserialize()?)
}

pub(super) fn write_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    value: acacia_binary::Value,
) -> Result<ImportResult, AssetRegistryError> {
    require_finite_numbers(&value, "", ctx.source_path())?;
    let bytes = acacia_binary::binary_value::encode(&value)
        .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", ctx.source_path())))?;
    write_payload(ctx, type_name, &bytes)
}

/// TOML spells `nan` and `inf`, which no runtime reader accepts; reject them
/// here and name the key that holds one.
fn require_finite_numbers(
    value: &acacia_binary::Value,
    path: &str,
    source_path: &str,
) -> Result<(), AssetRegistryError> {
    match value {
        acacia_binary::Value::Float(number) if !number.is_finite() => {
            Err(AssetRegistryError::Import(format!(
                "{source_path} `{path}` must be a finite number, got {number}"
            )))
        }
        acacia_binary::Value::Array(items) => {
            items.iter().enumerate().try_for_each(|(index, item)| {
                require_finite_numbers(item, &format!("{path}[{index}]"), source_path)
            })
        }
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

pub(super) fn write_payload(
    ctx: &ImportExecuteRequest,
    type_name: String,
    bytes: &[u8],
) -> Result<ImportResult, AssetRegistryError> {
    let output_path_str = ctx.output_path(ctx.asset_id());
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output_path, bytes)?;
    Ok(ImportResult::single(
        ctx.asset_id(),
        type_name,
        output_path.to_string_lossy().to_string(),
        ctx.asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect(),
    ))
}

pub(super) fn unsupported_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: &str,
    package: &str,
) -> Result<ImportResult, AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "{} requires engine package {package} to import {type_name}",
        ctx.source_path()
    )))
}
#[cfg(any(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "acacia-tilemap3d"
))]
pub(super) fn write_single_output(
    ctx: &ImportExecuteRequest,
    type_name: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let output_path = ctx.output_path(ctx.asset_id());
    let output_dir = Path::new(&output_path).parent().ok_or_else(|| {
        AssetRegistryError::Import("acaciadata cache path has no parent".to_string())
    })?;
    fs::create_dir_all(output_dir)?;
    fs::write(&output_path, bytes)?;
    Ok(ImportResult {
        outputs: vec![acacia_asset::ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: type_name.to_string(),
            output_path,
            dependencies,
        }],
    })
}

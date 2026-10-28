use super::*;

pub(super) fn bake_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(ctx.source_path());
    let text = fs::read_to_string(source)?;
    let value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path()))
    })?;
    write_typed_acaciadata(ctx, type_name, value)
}

pub(super) fn write_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    value: acacia_binary::Value,
) -> Result<ImportResult, AssetRegistryError> {
    let bytes = acacia_binary::binary_value::encode(&value);
    write_payload(ctx, type_name, &bytes)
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

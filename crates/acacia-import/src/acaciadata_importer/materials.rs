//! Material shaders and material instances, whose asset references bake to
//! the asset ids they resolve to.

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
};
use acacia_core::AssetId;

use super::registry::{TypedDataImporter, import_analysis};
use super::source::AcaciaDataSource;
use super::typed;

pub(super) const MATERIAL_INSTANCE_TYPE_NAME: &str = "acacia.material.materialinstance";
pub(super) const MATERIAL_INSTANCE_ACTION: &str = "resolved-shader-and-texture-references";
pub(super) const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
pub(super) const MATERIAL_SHADER_ACTION: &str = "resolved-shader-reference";

pub(super) struct MaterialShaderImporter;

impl TypedDataImporter for MaterialShaderImporter {
    fn type_name(&self) -> &'static str {
        MATERIAL_SHADER_TYPE_NAME
    }

    fn action(&self) -> String {
        format!("type:{MATERIAL_SHADER_TYPE_NAME}:{MATERIAL_SHADER_ACTION}")
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let references =
            material_shader_references(&source.deserialize()?, request.source_path())?;
        Ok(import_analysis(&self.action())?.with_resolved_asset_references(request, references)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_material_shader(request, source)
    }
}

pub(super) struct MaterialInstanceImporter;

impl TypedDataImporter for MaterialInstanceImporter {
    fn type_name(&self) -> &'static str {
        MATERIAL_INSTANCE_TYPE_NAME
    }

    fn action(&self) -> String {
        format!("type:{MATERIAL_INSTANCE_TYPE_NAME}:{MATERIAL_INSTANCE_ACTION}")
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let references =
            material_instance_references(&source.deserialize()?, request.source_path())?;
        Ok(import_analysis(&self.action())?.with_resolved_asset_references(request, references)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_material_instance(request, source)
    }
}

fn import_material_shader(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let mut value: acacia_binary::Value = source.deserialize()?;
    material_shader_references(&value, ctx.source_path())?;
    let reference = required_reference(&value, "shader", "material shader", ctx.source_path())?;
    let shader_id = resolve_import_reference(ctx, &reference, "shader")?;
    *value
        .get_mut("shader")
        .expect("validated material shader reference must remain present") =
        shader_id.to_string().into();

    if let Some(properties) = value
        .get_mut("properties")
        .and_then(acacia_binary::Value::as_array_mut)
    {
        for property in properties {
            let Some(property) = property.as_table_mut() else {
                continue;
            };
            if property.get("kind").and_then(acacia_binary::Value::as_str) != Some("texture2d") {
                continue;
            }
            let Some(reference) = property
                .get("default")
                .and_then(acacia_binary::Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            if is_nil_reference(&reference) {
                continue;
            }
            let name = property
                .get("name")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or("<unnamed>");
            let texture_id = resolve_import_reference(
                ctx,
                &reference,
                &format!("material texture default '{name}'"),
            )?;
            *property
                .get_mut("default")
                .expect("validated material texture default must remain present") =
                texture_id.to_string().into();
        }
    }
    typed::write_typed_acaciadata(ctx, MATERIAL_SHADER_TYPE_NAME.to_string(), value)
}

fn import_material_instance(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let mut value: acacia_binary::Value = source.deserialize()?;
    material_instance_references(&value, ctx.source_path())?;

    let shader_reference =
        required_reference(&value, "shader", "material instance", ctx.source_path())?;
    let shader_id = resolve_import_reference(ctx, &shader_reference, "material shader")?;
    *value
        .get_mut("shader")
        .expect("validated material instance shader must remain present") =
        shader_id.to_string().into();

    if let Some(properties) = value
        .get_mut("properties")
        .and_then(acacia_binary::Value::as_table_mut)
    {
        for (name, property) in properties {
            let Some(reference) = property.as_str().map(str::to_string) else {
                continue;
            };
            if is_nil_reference(&reference) {
                continue;
            }
            let texture_id = resolve_import_reference(
                ctx,
                &reference,
                &format!("material texture property '{name}'"),
            )?;
            *property = texture_id.to_string().into();
        }
    }

    typed::write_typed_acaciadata(ctx, MATERIAL_INSTANCE_TYPE_NAME.to_string(), value)
}

fn material_shader_references(
    value: &acacia_binary::Value,
    source_path: &str,
) -> Result<Vec<String>, AssetRegistryError> {
    let mut references = vec![required_reference(
        value,
        "shader",
        "material shader",
        source_path,
    )?];
    let Some(properties) = value.get("properties") else {
        return Ok(references);
    };
    let properties = properties.as_array().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{source_path} material shader `properties` must be an array"
        ))
    })?;
    for property in properties {
        let property = property.as_table().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{source_path} material shader property must be a table"
            ))
        })?;
        if property.get("kind").and_then(acacia_binary::Value::as_str) != Some("texture2d") {
            continue;
        }
        let Some(default) = property.get("default") else {
            continue;
        };
        let default = default
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "{source_path} material texture default must be a nonempty asset reference"
                ))
            })?;
        if !is_nil_reference(default) {
            references.push(default.to_string());
        }
    }
    Ok(references)
}

fn material_instance_references(
    value: &acacia_binary::Value,
    source_path: &str,
) -> Result<Vec<String>, AssetRegistryError> {
    let mut references = vec![required_reference(
        value,
        "shader",
        "material instance",
        source_path,
    )?];
    let Some(properties) = value.get("properties") else {
        return Ok(references);
    };
    let properties = properties.as_table().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{source_path} material instance `properties` must be a table"
        ))
    })?;
    for (name, property) in properties {
        let Some(reference) = property.as_str() else {
            continue;
        };
        if reference.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{source_path} material texture property '{name}' must not be empty"
            )));
        }
        if !is_nil_reference(reference) {
            references.push(reference.to_string());
        }
    }
    Ok(references)
}

pub(super) fn is_nil_reference(reference: &str) -> bool {
    reference
        .parse::<AssetId>()
        .is_ok_and(|asset_id| asset_id == AssetId::NIL)
}

pub(super) fn required_reference(
    value: &acacia_binary::Value,
    field: &str,
    kind: &str,
    source_path: &str,
) -> Result<String, AssetRegistryError> {
    value
        .get(field)
        .and_then(acacia_binary::Value::as_str)
        .filter(|reference| !reference.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{source_path} {kind} requires a nonempty string `{field}` asset reference"
            ))
        })
}

pub(super) fn resolve_import_reference(
    ctx: &ImportExecuteRequest,
    reference: &str,
    kind: &str,
) -> Result<AssetId, AssetRegistryError> {
    ctx.resolve_asset_reference(reference).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{} {kind} reference '{reference}' was not resolved during analysis",
            ctx.source_path()
        ))
    })
}

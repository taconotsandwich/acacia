//! Material shaders and material instances, whose asset references bake to
//! the asset ids they resolve to.

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error, resolved_reference};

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

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        material_shader_references(&source.deserialize()?)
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

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        material_instance_references(&source.deserialize()?)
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
    let references = material_shader_references(&value)?;
    let shader_id = resolved_reference(ctx, "shader", &references[0].reference)?;
    *value
        .get_mut("shader")
        .expect("validated material shader reference must remain present") = shader_id.to_string().into();

    if let Some(properties) = value.get_mut("properties").and_then(acacia_binary::Value::as_array_mut) {
        for (index, property) in properties.iter_mut().enumerate() {
            let Some(property) = property.as_table_mut() else {
                continue;
            };
            if property.get("kind").and_then(acacia_binary::Value::as_str) != Some("texture") {
                continue;
            }
            let Some(reference) = property
                .get("default")
                .and_then(acacia_binary::Value::as_table)
                .filter(|table| table.len() == 1)
                .and_then(|table| table.get("asset"))
                .and_then(acacia_binary::Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            if is_nil_reference(&reference) {
                continue;
            }
            let texture_id = resolved_reference(ctx, &format!("properties[{index}].default"), &reference)?;
            let default_table = property
                .get_mut("default")
                .and_then(acacia_binary::Value::as_table_mut)
                .expect("validated material texture default must remain present");
            *default_table
                .get_mut("asset")
                .expect("validated material texture asset reference must remain present") =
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
    let references = material_instance_references(&value)?;
    let shader_id = resolved_reference(ctx, "shader", &references[0].reference)?;
    *value
        .get_mut("shader")
        .expect("validated material instance shader must remain present") = shader_id.to_string().into();

    if let Some(properties) = value.get_mut("properties").and_then(acacia_binary::Value::as_table_mut) {
        for (name, property) in properties {
            let Some(reference) = property
                .as_table()
                .filter(|table| table.len() == 1)
                .and_then(|table| table.get("asset"))
                .and_then(acacia_binary::Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            if is_nil_reference(&reference) {
                continue;
            }
            let texture_id = resolved_reference(ctx, &format!("properties.{name}"), &reference)?;
            let asset_table = property
                .as_table_mut()
                .expect("validated material instance asset value must remain a table");
            *asset_table
                .get_mut("asset")
                .expect("validated material instance asset entry must remain present") = texture_id.to_string().into();
        }
    }

    typed::write_typed_acaciadata(ctx, MATERIAL_INSTANCE_TYPE_NAME.to_string(), value)
}

/// The shader, then each texture default a material shader names.
fn material_shader_references(value: &acacia_binary::Value) -> Result<Vec<FieldReference>, AssetRegistryError> {
    let mut references = vec![required_reference(value, "shader")?];
    let Some(properties) = value.get("properties") else {
        return Ok(references);
    };
    let properties = properties
        .as_array()
        .ok_or_else(|| field_error("properties", "must be an array of properties"))?;
    for (index, property) in properties.iter().enumerate() {
        let field = format!("properties[{index}]");
        let property = property
            .as_table()
            .ok_or_else(|| field_error(&field, "must be a table"))?;
        if property.get("kind").and_then(acacia_binary::Value::as_str) != Some("texture") {
            continue;
        }
        let Some(default) = property.get("default") else {
            continue;
        };
        let field = format!("{field}.default");
        let default = default
            .as_table()
            .filter(|table| table.len() == 1)
            .and_then(|table| table.get("asset"))
            .and_then(acacia_binary::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| field_error(&field, "must be a nonempty `{ asset = \"...\" }` value"))?;
        if !is_nil_reference(default) {
            references.push(FieldReference::new(field, default));
        }
    }
    Ok(references)
}

/// The shader, then each texture property a material instance names.
fn material_instance_references(value: &acacia_binary::Value) -> Result<Vec<FieldReference>, AssetRegistryError> {
    let mut references = vec![required_reference(value, "shader")?];
    let Some(properties) = value.get("properties") else {
        return Ok(references);
    };
    let properties = properties
        .as_table()
        .ok_or_else(|| field_error("properties", "must be a table of property values"))?;
    for (name, property) in properties {
        let Some(table) = property.as_table().filter(|table| table.len() == 1) else {
            continue;
        };
        let Some(asset) = table.get("asset") else {
            continue;
        };
        let field = format!("properties.{name}");
        let reference = asset
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| field_error(&field, "must not be empty"))?;
        if !is_nil_reference(reference) {
            references.push(FieldReference::new(field, reference));
        }
    }
    Ok(references)
}

pub(super) fn is_nil_reference(reference: &str) -> bool {
    reference
        .parse::<AssetId>()
        .is_ok_and(|asset_id| asset_id == AssetId::NIL)
}

fn required_reference(value: &acacia_binary::Value, field: &str) -> Result<FieldReference, AssetRegistryError> {
    value
        .get(field)
        .and_then(acacia_binary::Value::as_str)
        .filter(|reference| !reference.is_empty())
        .map(|reference| FieldReference::new(field, reference))
        .ok_or_else(|| field_error(field, "must be a nonempty asset reference"))
}

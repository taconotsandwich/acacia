//! `acacia.terrain.shapeprofile` sources, which bake as generic typed data with
//! their texture and sprite references as import dependencies.

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_binary::{Table, Value};

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error};

const SHAPE_PROFILE_TYPE_NAME: &str = "acacia.terrain.shapeprofile";

pub(super) struct ShapeProfileImporter;

impl TypedDataImporter for ShapeProfileImporter {
    fn type_name(&self) -> &'static str {
        SHAPE_PROFILE_TYPE_NAME
    }

    fn action(&self) -> String {
        format!("type:{SHAPE_PROFILE_TYPE_NAME}:references-v1")
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        shape_profile_references(&source.deserialize()?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        typed::bake_typed_acaciadata(request, SHAPE_PROFILE_TYPE_NAME.to_string(), source)
    }
}

/// The fill's textures, each angle range's sprites and each corner's sprite.
fn shape_profile_references(value: &Value) -> Result<Vec<FieldReference>, AssetRegistryError> {
    let mut references = Vec::new();
    if let Some(fill) = value.get("fill") {
        let fill = fill
            .as_table()
            .ok_or_else(|| field_error("fill", "must be a table"))?;
        reference(fill, "texture", "fill.texture", &mut references)?;
        reference(fill, "normal_map", "fill.normal_map", &mut references)?;
    }
    for (index, range) in tables(value, "angle_ranges")?.into_iter().enumerate() {
        if let Some(sprites) = range.get("sprites") {
            let field = format!("angle_ranges[{index}].sprites");
            let sprites = sprites
                .as_array()
                .ok_or_else(|| field_error(&field, "must be an array"))?;
            for (sprite_index, sprite) in sprites.iter().enumerate() {
                references.push(string(sprite, format!("{field}[{sprite_index}]"))?);
            }
        }
    }
    for (index, corner) in tables(value, "corners")?.into_iter().enumerate() {
        let field = format!("corners[{index}].sprite");
        reference(corner, "sprite", &field, &mut references)?;
    }
    Ok(references)
}

fn tables<'a>(value: &'a Value, key: &str) -> Result<Vec<&'a Table>, AssetRegistryError> {
    let Some(values) = value.get(key) else {
        return Ok(Vec::new());
    };
    let values = values
        .as_array()
        .ok_or_else(|| field_error(key, "must be an array"))?;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_table()
                .ok_or_else(|| field_error(format!("{key}[{index}]"), "must be a table"))
        })
        .collect()
}

fn reference(
    table: &Table,
    key: &str,
    field: &str,
    references: &mut Vec<FieldReference>,
) -> Result<(), AssetRegistryError> {
    if let Some(value) = table.get(key) {
        references.push(string(value, field.to_string())?);
    }
    Ok(())
}

fn string(value: &Value, field: String) -> Result<FieldReference, AssetRegistryError> {
    match value.as_str() {
        Some(reference) => Ok(FieldReference::new(field, reference)),
        None => Err(field_error(field, "must be a string asset reference")),
    }
}

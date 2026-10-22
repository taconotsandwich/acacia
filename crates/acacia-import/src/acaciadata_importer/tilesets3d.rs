//! `acacia.tilemap.tileset3d` sources. Every part's mesh and material, a
//! tile's collision mesh and its preview are import dependencies, and the
//! baked asset names each of them by id.

use super::materials::{is_nil_reference, required_reference, resolve_import_reference};
use super::*;

const TILE_REFERENCE_FIELDS: [&str; 2] = ["preview", "collision_mesh"];
const PART_REFERENCE_FIELDS: [&str; 2] = ["mesh", "material"];

pub(super) fn tileset3d_references(
    value: &acacia_binary::Value,
    source_path: &str,
) -> Result<Vec<String>, AssetRegistryError> {
    let mut references = Vec::new();
    let Some(tiles) = value.get("tiles") else {
        return Ok(references);
    };
    let tiles = tiles.as_array().ok_or_else(|| {
        AssetRegistryError::Import(format!("{source_path} tileset `tiles` must be an array"))
    })?;
    for (index, tile) in tiles.iter().enumerate() {
        for field in TILE_REFERENCE_FIELDS {
            let Some(reference) = tile.get(field) else {
                continue;
            };
            let reference = reference
                .as_str()
                .filter(|reference| !reference.is_empty())
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "{source_path} tileset tile {index} `{field}` must be a nonempty asset reference"
                    ))
                })?;
            if !is_nil_reference(reference) {
                references.push(reference.to_string());
            }
        }
        let Some(parts) = tile.get("parts") else {
            continue;
        };
        let parts = parts.as_array().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{source_path} tileset tile {index} `parts` must be an array"
            ))
        })?;
        for (part_index, part) in parts.iter().enumerate() {
            for field in PART_REFERENCE_FIELDS {
                let kind = format!("tileset tile {index} part {part_index}");
                let reference = required_reference(part, field, &kind, source_path)?;
                if !is_nil_reference(&reference) {
                    references.push(reference);
                }
            }
        }
    }
    Ok(references)
}

pub(super) fn import_tileset3d(
    ctx: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(ctx.source_path())?;
    let mut value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path()))
    })?;
    tileset3d_references(&value, ctx.source_path())?;

    let tiles = value
        .get_mut("tiles")
        .and_then(acacia_binary::Value::as_array_mut);
    for (index, tile) in tiles.into_iter().flatten().enumerate() {
        for field in TILE_REFERENCE_FIELDS {
            resolve_field(ctx, tile, field, &format!("tileset tile {index} `{field}`"))?;
        }
        let parts = tile
            .get_mut("parts")
            .and_then(acacia_binary::Value::as_array_mut);
        for (part_index, part) in parts.into_iter().flatten().enumerate() {
            for field in PART_REFERENCE_FIELDS {
                let kind = format!("tileset tile {index} part {part_index} `{field}`");
                resolve_field(ctx, part, field, &kind)?;
            }
        }
    }
    typed::write_typed_acaciadata(ctx, TILESET_3D_TYPE_NAME.to_string(), value)
}

/// Replace the reference at `field` with the id analysis resolved it to.
/// A missing field or the nil id stays as written.
fn resolve_field(
    ctx: &ImportExecuteRequest,
    table: &mut acacia_binary::Value,
    field: &str,
    kind: &str,
) -> Result<(), AssetRegistryError> {
    let Some(slot) = table.get_mut(field) else {
        return Ok(());
    };
    let Some(reference) = slot.as_str().map(str::to_string) else {
        return Ok(());
    };
    if is_nil_reference(&reference) {
        return Ok(());
    }
    *slot = resolve_import_reference(ctx, &reference, kind)?
        .to_string()
        .into();
    Ok(())
}

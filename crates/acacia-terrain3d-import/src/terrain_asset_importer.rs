//! Typed `.acaciadata` importer for `acacia.terrain.terraindata`.
//!
//! Resolves both layer textures and tile asset references during analysis so
//! missing references fail import and reverse-dependency queries see every tile
//! a terrain lists, while emitting only layer textures in
//! `ImportOutput::dependencies` so loading a `TerrainData` never eagerly loads
//! its streamed `.terrain-tile` assets.

use std::collections::{BTreeSet, HashSet};

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::{Asset, AssetId};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error, resolved_reference};
use acacia_terrain::{
    MAX_LAYERS, StoredPhysicsSection, StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer, StoredTerrainTile,
    TerrainData, validate_stored_header, validate_stored_physics, validate_stored_terrain_data,
};
use serde::Deserialize;

const TERRAIN_DATA_TYPE_NAME: &str = TerrainData::TYPE_NAME;
const TERRAIN_DATA_ACTION: &str = "resolved-layers-and-tiles";

/// `.acaciadata` importer for `acacia.terrain.terraindata` sources.
pub struct TerrainDataImporter;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceTerrainData {
    #[serde(rename = "type", default)]
    _type_name: Option<String>,
    terrain: StoredTerrainHeader,
    #[serde(default)]
    layers: Vec<SourceTerrainLayer>,
    physics: StoredPhysicsSection,
    #[serde(default)]
    tiles: Vec<SourceTerrainTile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceTerrainLayer {
    name: String,
    albedo: String,
    #[serde(default)]
    normal: Option<String>,
    roughness: f32,
    #[serde(default)]
    roughness_map: Option<String>,
    tiling: [f32; 2],
    height_scale: f32,
    #[serde(default)]
    height_map: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceTerrainTile {
    coord: [u32; 2],
    tile: String,
}

impl TypedDataImporter for TerrainDataImporter {
    fn type_name(&self) -> &'static str {
        TERRAIN_DATA_TYPE_NAME
    }

    fn action(&self) -> String {
        format!("type:{TERRAIN_DATA_TYPE_NAME}:{TERRAIN_DATA_ACTION}")
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let parsed: SourceTerrainData = source.deserialize()?;
        validate_source(&parsed)?;
        collect_references(&parsed)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let parsed: SourceTerrainData = source.deserialize()?;
        validate_source(&parsed)?;

        let mut layer_dependencies = Vec::new();
        let mut seen_layer_deps = HashSet::new();
        let mut record_layer_dep = |id: AssetId| {
            if seen_layer_deps.insert(id) {
                layer_dependencies.push(id);
            }
        };

        let mut layers = Vec::with_capacity(parsed.layers.len());
        for (index, layer) in parsed.layers.into_iter().enumerate() {
            let albedo = resolve_non_nil(request, &format!("layers[{index}].albedo"), &layer.albedo)?;
            record_layer_dep(albedo);
            let normal = resolve_optional(request, &format!("layers[{index}].normal"), layer.normal.as_deref())?;
            if let Some(id) = normal {
                record_layer_dep(id);
            }
            let roughness_map = resolve_optional(
                request,
                &format!("layers[{index}].roughness_map"),
                layer.roughness_map.as_deref(),
            )?;
            if let Some(id) = roughness_map {
                record_layer_dep(id);
            }
            let height_map = resolve_optional(
                request,
                &format!("layers[{index}].height_map"),
                layer.height_map.as_deref(),
            )?;
            if let Some(id) = height_map {
                record_layer_dep(id);
            }
            layers.push(StoredTerrainLayer {
                name: layer.name,
                albedo,
                normal,
                roughness: layer.roughness,
                roughness_map,
                tiling: layer.tiling,
                height_scale: layer.height_scale,
                height_map,
            });
        }

        let mut tiles = Vec::with_capacity(parsed.tiles.len());
        for (index, tile) in parsed.tiles.into_iter().enumerate() {
            let id = resolve_non_nil(request, &format!("tiles[{index}].tile"), &tile.tile)?;
            tiles.push(StoredTerrainTile {
                coord: tile.coord,
                tile: id,
            });
        }

        let stored = StoredTerrainData {
            type_name: Some(TERRAIN_DATA_TYPE_NAME.to_string()),
            terrain: parsed.terrain,
            layers,
            physics: parsed.physics,
            tiles,
        };
        validate_stored_terrain_data(&stored)
            .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;

        let value = acacia_binary::to_value(&stored)
            .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;
        layer_dependencies.sort_by_key(AssetId::value);
        let output = typed::write_typed_acaciadata_output(
            request,
            request.asset_id(),
            None,
            TERRAIN_DATA_TYPE_NAME.to_string(),
            value,
            layer_dependencies,
        )?;
        Ok(ImportResult { outputs: vec![output] })
    }
}

fn validate_source(source: &SourceTerrainData) -> Result<(), AssetRegistryError> {
    if source.layers.len() > MAX_LAYERS {
        return Err(field_error(
            "layers",
            format!(
                "terrain has {} layers, exceeds MAX_LAYERS={MAX_LAYERS}",
                source.layers.len()
            ),
        ));
    }
    validate_stored_header(&source.terrain).map_err(|error| field_error("terrain", error.to_string()))?;
    validate_stored_physics(&source.physics).map_err(|error| field_error("physics", error.to_string()))?;
    for (index, layer) in source.layers.iter().enumerate() {
        if !(layer.roughness.is_finite() && (0.0..=1.0).contains(&layer.roughness)) {
            return Err(field_error(
                format!("layers[{index}].roughness"),
                format!("must be finite in [0.0, 1.0], got {}", layer.roughness),
            ));
        }
        if !(layer.height_scale.is_finite() && (0.0..=1.0).contains(&layer.height_scale)) {
            return Err(field_error(
                format!("layers[{index}].height_scale"),
                format!("must be finite in [0.0, 1.0], got {}", layer.height_scale),
            ));
        }
        for (axis_index, axis) in ["tiling[0]", "tiling[1]"].into_iter().enumerate() {
            let value = layer.tiling[axis_index];
            if !(value.is_finite() && value > 0.0) {
                return Err(field_error(
                    format!("layers[{index}].{axis}"),
                    format!("must be finite and positive, got {value}"),
                ));
            }
        }
    }
    let grid = source.terrain.grid_size;
    let mut seen_coords = BTreeSet::new();
    for (index, tile) in source.tiles.iter().enumerate() {
        if tile.coord[0] >= grid[0] || tile.coord[1] >= grid[1] {
            return Err(field_error(
                format!("tiles[{index}].coord"),
                format!(
                    "[{}, {}] is outside grid_size [{}, {}]",
                    tile.coord[0], tile.coord[1], grid[0], grid[1]
                ),
            ));
        }
        if !seen_coords.insert(tile.coord) {
            return Err(field_error(
                format!("tiles[{index}].coord"),
                format!("duplicate tile coordinate [{}, {}]", tile.coord[0], tile.coord[1]),
            ));
        }
    }
    Ok(())
}

fn collect_references(source: &SourceTerrainData) -> Result<Vec<FieldReference>, AssetRegistryError> {
    let mut references = Vec::new();
    for (index, layer) in source.layers.iter().enumerate() {
        push_required_reference(&mut references, format!("layers[{index}].albedo"), &layer.albedo)?;
        for (field, value) in [
            ("normal", layer.normal.as_deref()),
            ("roughness_map", layer.roughness_map.as_deref()),
            ("height_map", layer.height_map.as_deref()),
        ] {
            if let Some(reference) = value {
                push_required_reference(&mut references, format!("layers[{index}].{field}"), reference)?;
            }
        }
    }
    for (index, tile) in source.tiles.iter().enumerate() {
        push_required_reference(&mut references, format!("tiles[{index}].tile"), &tile.tile)?;
    }
    Ok(references)
}

fn push_required_reference(
    references: &mut Vec<FieldReference>,
    field: String,
    reference: &str,
) -> Result<(), AssetRegistryError> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        return Err(field_error(field, "must be a nonempty asset reference"));
    }
    if trimmed.parse::<AssetId>().is_ok_and(|id| id == AssetId::NIL) {
        return Err(field_error(field, "must not be the nil asset id"));
    }
    references.push(FieldReference::new(field, trimmed));
    Ok(())
}

fn resolve_non_nil(
    request: &ImportExecuteRequest,
    field: &str,
    reference: &str,
) -> Result<AssetId, AssetRegistryError> {
    let trimmed = reference.trim();
    let id = resolved_reference(request, field, trimmed)?;
    if id == AssetId::NIL {
        return Err(field_error(field, "must not be the nil asset id"));
    }
    Ok(id)
}

fn resolve_optional(
    request: &ImportExecuteRequest,
    field: &str,
    reference: Option<&str>,
) -> Result<Option<AssetId>, AssetRegistryError> {
    match reference {
        Some(reference) => Ok(Some(resolve_non_nil(request, field, reference)?)),
        None => Ok(None),
    }
}

#[cfg(test)]
#[path = "tests/terrain_asset_importer/mod.rs"]
mod tests;

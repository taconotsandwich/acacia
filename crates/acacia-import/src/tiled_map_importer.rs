//! Tiled map editor `.tmx` / `.tmj` importer.
//!
//! Reads a Tiled map file and emits:
//! - One packed `.acacia` asset (primary output, type `Node`) with one root
//!   node, one child per tile layer (carrying a `Tilemap` component), and one
//!   child per object in every object layer.
//! - One `Texture` + `TextureAtlas` + N `Sprite` + one `Tileset` per embedded
//!   or external tileset.
//! - One `.bin` `TileData` blob per tile layer.
//!
//! # Multi-tileset layers
//!
//! A single Tiled tile layer can reference tiles from multiple embedded
//! tilesets (Mozilla BrowserQuest is a canonical example: `tilesheet` for
//! terrain plus `Mobs` for creatures). For each tile layer, this importer
//! partitions cells by which tileset their GID belongs to and emits one
//! `TileData` + one child Tilemap node per (layer × tileset) pair that has
//! at least one in-range cell. Every tileset slice uses the uniform
//! `tile_data/{layer_id}/{first_gid}.bin` subasset key and a `_ts{first_gid}` child
//! suffix.
//!
//! # Flip bits
//!
//! Tiled's horizontal, vertical, and diagonal GID flags are retained in each
//! canonical `TileCell`. The hexagonal-map-only 120-degree rotation flag is
//! rejected alongside hexagonal projection.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportAnalysis, ImportContext, ImportOutput, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_core::AssetId;
use acacia_node::file::{
    NodeData, NodeFile, NodeHeader, NodeSettings, Transform2DData, COMPONENT_FIELDS_FIELD,
};
use acacia_node::NodeDimension;
use acacia_tilemap::tilemap::Projection;
use uuid::Uuid;

use crate::tiled_map::{Layer, ObjectShape, TiledMap};

mod tile_layers;
mod tilesets;
mod validation;

use tile_layers::{emit_tile_layer_data, projection_for_orientation};
use validation::validate_supported_map;

/// Importer fingerprint for binary Tiled sidecar payloads.
pub const TILED_MAP_IMPORTER_FINGERPRINT: &str = "canonical-tile-cell-transforms";

/// Half a pixel — well below sub-pixel rounding noise in Tiled's JSON/XML output,
/// but tight enough to reject genuine non-circular ellipses.
const ELLIPSE_CIRCULARITY_TOLERANCE: f64 = 0.5;

pub struct TiledMapImporter;

impl Importer for TiledMapImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tiled-map",
            TILED_MAP_IMPORTER_FINGERPRINT,
            "acacia-render2d",
            ["tmx", "tmj"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        source: &Path,
        _asset_dir: &Path,
        _settings: &acacia_asset::ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let text = fs::read_to_string(source)?;
        let map = crate::tiled_map::from_str(&text).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to analyze Tiled map '{}': {error}",
                source.display()
            ))
        })?;
        Ok(ImportAnalysis {
            fingerprint_inputs: tilesets::fingerprint_inputs(source, &map),
            claimed_sources: Vec::new(),
        })
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Step 1: read + parse the map file.
        let text = fs::read_to_string(&source_path)?;

        let map = parse_tiled_map(&text, &ext).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse Tiled map '{}': {err}",
                source_path.display()
            ))
        })?;

        if map.infinite {
            return Err(AssetRegistryError::Import(format!(
                "infinite maps are not supported (file: '{}')",
                source_path.display()
            )));
        }
        validate_supported_map(&map)?;
        let projection = projection_for_orientation(map.orientation)?;

        let source_stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("map");

        // Set up cache directory.
        let cache_bin = ctx.cache_path(ctx.asset_id);
        let cache_path_obj = Path::new(&cache_bin);
        let cache_parent = cache_path_obj.parent().ok_or_else(|| {
            AssetRegistryError::Import("map cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;

        let (mut all_outputs, tileset_infos) = tilesets::emit(ctx, &source_path, &map)?;

        let tile_layer_node_infos = emit_tile_layer_data(
            ctx,
            cache_parent,
            &map,
            projection,
            &tileset_infos,
            &mut all_outputs,
        )?;
        // Step 5: Build the .node file.
        let root_uuid = stable_node_uuid(ctx.asset_id, "root");
        let mut nodes: Vec<NodeData> = vec![NodeData {
            id: root_uuid,
            name: source_stem.to_string(),
            order: 0,
            parent: None,
            // Strict v1 requires the `dimension` key on every node; every node
            // this importer produces carries a 2D transform.
            dimension: Some(NodeDimension::D2.as_serialized_key().to_string()),
            transform_3d: None,
            transform_2d: Some(Transform2DData::default()),
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }];

        // Tile-layer child nodes. With multi-tileset dispatch, one Tiled tile
        // layer can expand into multiple sibling nodes — one per
        // (layer × tileset) slice that contributed at least one tile.
        for (idx, info) in tile_layer_node_infos.iter().enumerate() {
            let node_uuid = stable_node_uuid(ctx.asset_id, &info.node_fragment);

            let (tilemap_key, tilemap_payload) = stable_component_payload(
                "acacia.render2d.Tilemap",
                &[
                    (
                        "Tileset",
                        acacia_binary::Value::String(info.tileset_id.to_string()),
                    ),
                    (
                        "TileData",
                        acacia_binary::Value::String(info.tile_data_id.to_string()),
                    ),
                    (
                        "SizeX",
                        acacia_binary::Value::Integer(info.layer_width as i64),
                    ),
                    (
                        "SizeY",
                        acacia_binary::Value::Integer(info.layer_height as i64),
                    ),
                    ("SortLayer", acacia_binary::Value::Integer(0)),
                    (
                        "SortOrder",
                        acacia_binary::Value::Integer(info.sort_order as i64),
                    ),
                    (
                        "Projection",
                        acacia_binary::Value::String(
                            match info.projection {
                                Projection::Orthogonal => "Orthogonal",
                                Projection::Isometric => "Isometric",
                            }
                            .to_string(),
                        ),
                    ),
                ],
            )?;

            let mut components = acacia_binary::Table::new();
            components.insert(tilemap_key, tilemap_payload);

            nodes.push(NodeData {
                id: node_uuid,
                name: info.node_name.clone(),
                order: idx as i32,
                parent: Some(root_uuid),
                dimension: Some(NodeDimension::D2.as_serialized_key().to_string()),
                transform_3d: None,
                transform_2d: Some(Transform2DData {
                    position: [info.offset_x as f32, info.offset_y as f32],
                    rotation: 0.0,
                    scale: [1.0, 1.0],
                }),
                components,
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            });
        }

        // Object-layer child nodes.
        let mut obj_node_idx: usize = tile_layer_node_infos.len();
        for layer in &map.layers {
            let Layer::Object(obj_layer) = layer else {
                continue;
            };

            for obj in &obj_layer.objects {
                let node_uuid = stable_node_uuid(ctx.asset_id, &format!("object/{}", obj.id));

                let mut components = acacia_binary::Table::new();

                // Build Collider2D component based on shape.
                let collider_fields: Option<Vec<(&str, acacia_binary::Value)>> = match &obj.shape {
                    ObjectShape::Rectangle if obj.width > 0.0 && obj.height > 0.0 => Some(vec![
                        ("shape", acacia_binary::Value::String("box".to_string())),
                        (
                            "half_extents",
                            acacia_binary::Value::Array(vec![
                                acacia_binary::Value::Float(obj.width / 2.0),
                                acacia_binary::Value::Float(obj.height / 2.0),
                            ]),
                        ),
                    ]),
                    ObjectShape::Ellipse
                        if (obj.width - obj.height).abs() < ELLIPSE_CIRCULARITY_TOLERANCE =>
                    {
                        Some(vec![
                            ("shape", acacia_binary::Value::String("circle".to_string())),
                            ("radius", acacia_binary::Value::Float(obj.width / 2.0)),
                        ])
                    }
                    ObjectShape::Polygon { points } => {
                        let verts = acacia_binary::Value::Array(
                            points
                                .iter()
                                .map(|[px, py]| {
                                    acacia_binary::Value::Array(vec![
                                        acacia_binary::Value::Float(*px),
                                        acacia_binary::Value::Float(*py),
                                    ])
                                })
                                .collect(),
                        );
                        Some(vec![
                            ("shape", acacia_binary::Value::String("polygon".to_string())),
                            ("vertices", verts),
                        ])
                    }
                    ObjectShape::Polyline { points } => {
                        if points.len() == 2 {
                            let a = &points[0];
                            let b = &points[1];
                            Some(vec![
                                ("shape", acacia_binary::Value::String("edge".to_string())),
                                (
                                    "a",
                                    acacia_binary::Value::Array(vec![
                                        acacia_binary::Value::Float(a[0]),
                                        acacia_binary::Value::Float(a[1]),
                                    ]),
                                ),
                                (
                                    "b",
                                    acacia_binary::Value::Array(vec![
                                        acacia_binary::Value::Float(b[0]),
                                        acacia_binary::Value::Float(b[1]),
                                    ]),
                                ),
                            ])
                        } else {
                            tracing::warn!(
                                "Object '{}' (id={}) in layer '{}': polyline with {} points \
                                 converted to polygon (edge shape requires exactly 2 points)",
                                obj.name,
                                obj.id,
                                obj_layer.name,
                                points.len()
                            );
                            let verts = acacia_binary::Value::Array(
                                points
                                    .iter()
                                    .map(|[px, py]| {
                                        acacia_binary::Value::Array(vec![
                                            acacia_binary::Value::Float(*px),
                                            acacia_binary::Value::Float(*py),
                                        ])
                                    })
                                    .collect(),
                            );
                            Some(vec![
                                ("shape", acacia_binary::Value::String("polygon".to_string())),
                                ("vertices", verts),
                            ])
                        }
                    }
                    ObjectShape::Ellipse => {
                        // Non-circular ellipse — no collider.
                        tracing::warn!(
                            "Object '{}' (id={}) in layer '{}': non-circular ellipse \
                             (width={}, height={}) has no Collider2D equivalent; skipping collider",
                            obj.name,
                            obj.id,
                            obj_layer.name,
                            obj.width,
                            obj.height
                        );
                        None
                    }
                    ObjectShape::Point | ObjectShape::Tile { .. } | ObjectShape::Rectangle => {
                        // Rectangle with zero size or Tile/Point: no collider.
                        None
                    }
                };

                if let Some(fields) = collider_fields {
                    let (collider_key, collider_payload) =
                        stable_component_payload("acacia.physics2d.Collider2D", &fields)?;
                    components.insert(collider_key, collider_payload);
                }

                // Properties: emit as a passthrough component.
                // Placeholder for a real property component in a follow-on.
                // For now we emit an info-level trace if properties are present.
                if !obj.properties.is_empty() {
                    tracing::info!(
                        "Object '{}' (id={}) in layer '{}' has {} custom properties; \
                         property components are not yet implemented (follow-on).",
                        obj.name,
                        obj.id,
                        obj_layer.name,
                        obj.properties.len()
                    );
                }

                // Position offset for box/circle shapes (top-left -> center).
                let (pos_x, pos_y) = match &obj.shape {
                    ObjectShape::Rectangle if obj.width > 0.0 && obj.height > 0.0 => {
                        (obj.x + obj.width / 2.0, obj.y + obj.height / 2.0)
                    }
                    ObjectShape::Ellipse => (obj.x + obj.width / 2.0, obj.y + obj.height / 2.0),
                    _ => (obj.x, obj.y),
                };

                nodes.push(NodeData {
                    id: node_uuid,
                    name: if obj.name.is_empty() {
                        format!("Object{}", obj.id)
                    } else {
                        obj.name.clone()
                    },
                    order: obj_node_idx as i32,
                    parent: Some(root_uuid),
                    dimension: Some(NodeDimension::D2.as_serialized_key().to_string()),
                    transform_3d: None,
                    transform_2d: Some(Transform2DData {
                        position: [pos_x as f32, pos_y as f32],
                        rotation: obj.rotation.to_radians() as f32,
                        scale: [1.0, 1.0],
                    }),
                    components,
                    scripts: acacia_binary::Table::new(),
                    refs: Default::default(),
                    instance: None,
                    overrides: None,
                });
                obj_node_idx += 1;
            }
        }

        // Step 6: Pack the NodeFile into the sole importer-emitted runtime form.
        let node_file = NodeFile {
            header: NodeHeader {
                id: stable_node_uuid(ctx.asset_id, "file"),
                name: source_stem.to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes,
        };
        let node_bytes = acacia_node::binary::write_binary(&node_file).map_err(|err| {
            AssetRegistryError::Import(format!("node file packing failed: {err}"))
        })?;
        let node_output_path = cache_parent.join(format!("{}.acacia", ctx.asset_id));
        fs::write(&node_output_path, &node_bytes)?;
        let node_hash = hash_bytes(&node_bytes);

        let primary = ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Node".to_string(),
            output_path: node_output_path.to_string_lossy().to_string(),
            output_hash: node_hash.clone(),
            dependencies: Vec::new(),
        };

        let mut outputs = Vec::with_capacity(1 + all_outputs.len());
        outputs.push(primary);
        outputs.append(&mut all_outputs);

        Ok(ImportResult { outputs })
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn parse_tiled_map(text: &str, _ext: &str) -> Result<TiledMap, crate::tiled_map::TiledParseError> {
    crate::tiled_map::from_str(text)
}

/// Derive a deterministic `Uuid` for a node within this map import.
fn stable_node_uuid(asset_id: AssetId, fragment: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("acacia://node/{asset_id}#{fragment}").as_bytes(),
    )
}

/// Encode a component payload in the canonical `stable_component_payload`
/// format used by `fbx_importer.rs`. Fields are keyed by `FieldId` (derived
/// from `component_key + "." + field_path`).
fn stable_component_payload(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> Result<(String, acacia_binary::Value), AssetRegistryError> {
    let key = DescriptorKey::new(component_key)
        .map_err(|err| AssetRegistryError::Import(format!("invalid component key: {err}")))?;
    let mut encoded_fields = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded_fields),
    );
    Ok((
        key.descriptor_id().to_string(),
        acacia_binary::Value::Table(payload),
    ))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;

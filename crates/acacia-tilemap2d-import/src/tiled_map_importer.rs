//! Tiled map editor `.tmx` / `.tmj` importer.
//!
//! Reads a Tiled map file and emits:
//! - One packed `.acacia` asset (primary output, type `Node`) with one root
//!   node, one child per tile layer (carrying a `Tilemap` component), and one
//!   child per object in every object layer.
//! - One `Texture` + `TextureAtlas` + N `Sprite` + one `Tileset2D` per embedded
//!   or external tileset.
//! - One `.acaciadata` `TileData2D` blob per contributing tile-layer/tileset pair.
//!
//! # Multi-tileset layers
//!
//! A single Tiled tile layer can reference tiles from multiple embedded
//! tilesets (Mozilla BrowserQuest is a canonical example: `tilesheet` for
//! terrain plus `Mobs` for creatures). For each tile layer, this importer
//! partitions cells by which tileset their GID belongs to and emits one
//! `TileData2D` + one child Tilemap node per (layer × tileset) pair that has
//! at least one in-range cell. Every tileset slice uses the uniform
//! `tile_data/{layer_id}/{first_gid}.acaciadata` subasset key and a
//! `_ts{first_gid}` child suffix.
//!
//! # Flip bits
//!
//! Tiled's horizontal, vertical, and diagonal GID flags are retained in each
//! canonical `TileCell2D`. The hexagonal-map-only 120-degree rotation flag is
//! rejected alongside hexagonal projection.
//!
//! # Tint
//!
//! A tile layer's `tintcolor` becomes the `Color` of each Tilemap node it
//! expands into; a layer without one leaves the field out, so it reads as
//! white.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_node::file::{NodeData, NodeFile, NodeHeader, NodeSettings, transforms::TransformData2D};
use acacia_node::{DescriptorField, NodeDimension, stable_component_payload, stable_node_uuid};
use acacia_tilemap::tilemap::TilemapProjection;

use crate::tiled_map::{Layer, ObjectShape, TiledMap};

mod tile_layers;
mod tilesets;
mod validation;

use tile_layers::{emit_tile_layer_data, projection_for_orientation};
use validation::validate_supported_map;

/// Importer algorithm identity for binary Tiled sidecar payloads.
pub const TILED_MAP_IMPORTER_ALGORITHM: &str =
    "atex-imgio-typed-payload-tile-cell-transforms-acaciadata-record-mask-tile-animation-cell-bounds-navigation";

/// Half a pixel — well below sub-pixel rounding noise in Tiled's JSON/XML output,
/// but tight enough to reject genuine non-circular ellipses.
const ELLIPSE_CIRCULARITY_TOLERANCE: f64 = 0.5;

pub struct TiledMapImporter;

impl Importer for TiledMapImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tiled-map",
            TILED_MAP_IMPORTER_ALGORITHM,
            "acacia-rendering2d",
            ["tmx", "tmj"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let text = fs::read_to_string(source)?;
        let map = crate::tiled_map::from_str(&text).map_err(|error| {
            AssetRegistryError::Import(format!("failed to analyze Tiled map '{}': {error}", source.display()))
        })?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(tilesets::source_inputs(source, &map))?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(ctx.source_path());
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Step 1: read + parse the map file.
        let text = fs::read_to_string(&source_path)?;

        let map = parse_tiled_map(&text, &ext).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse Tiled map '{}': {err}", source_path.display()))
        })?;

        if map.infinite {
            return Err(AssetRegistryError::Import(format!(
                "infinite maps are not supported (file: '{}')",
                source_path.display()
            )));
        }
        validate_supported_map(&map)?;
        let projection = projection_for_orientation(map.orientation)?;

        let source_stem = source_path.file_stem().and_then(|s| s.to_str()).unwrap_or("map");

        let staging_path = ctx.output_path(ctx.asset_id());
        let output_dir = Path::new(&staging_path)
            .parent()
            .ok_or_else(|| AssetRegistryError::Import("map cache path has no parent".to_string()))?;
        fs::create_dir_all(output_dir)?;
        let node_output_path = output_dir.join(format!("{}.acacia", ctx.asset_id()));

        let (mut all_outputs, tileset_infos) = tilesets::emit(ctx, &source_path, &map)?;

        let tile_layer_node_infos = emit_tile_layer_data(ctx, &map, projection, &tileset_infos, &mut all_outputs)?;
        // Step 5: Build the .node file.
        let root_uuid = stable_node_uuid(ctx.asset_id(), "root");
        let mut nodes: Vec<NodeData> = vec![NodeData {
            id: root_uuid,
            name: source_stem.into(),
            order: 0,
            parent: None,
            // Strict v1 requires the `dimension` key on every node; every node
            // this importer produces carries a 2D transform.
            dimension: Some(acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::D2).into()),
            transform_3d: None,
            transform_2d: Some(TransformData2D::default()),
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
            let node_uuid = stable_node_uuid(ctx.asset_id(), &info.node_fragment);

            let (tilemap_key, tilemap_payload) = stable_component_payload(
                "acacia.render2d.Tilemap2D",
                &[
                    ("Tileset", acacia_binary::Value::String(info.tileset_id.to_string())),
                    ("TileData", acacia_binary::Value::String(info.tile_data_id.to_string())),
                    ("SortLayer", acacia_binary::Value::Integer(0)),
                    ("SortOrder", acacia_binary::Value::Integer(info.sort_order as i64)),
                    (
                        "Projection",
                        acacia_binary::Value::String(
                            match info.projection {
                                TilemapProjection::Orthogonal => "Orthogonal",
                                TilemapProjection::Isometric => "Isometric",
                                other => {
                                    return Err(AssetRegistryError::Import(format!(
                                        "tilemap projection {other:?} has no node value"
                                    )));
                                }
                            }
                            .to_string(),
                        ),
                    ),
                ]
                .into_iter()
                .chain(info.tint_color.map(|tint| ("Color", tint.to_color().encode_field())))
                .collect::<Vec<_>>(),
            )
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;

            let mut components = acacia_binary::Table::new();
            components.insert(tilemap_key, tilemap_payload);

            nodes.push(NodeData {
                id: node_uuid,
                name: info.node_name.as_str().into(),
                order: idx as i32,
                parent: Some(root_uuid),
                dimension: Some(acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::D2).into()),
                transform_3d: None,
                transform_2d: Some(TransformData2D {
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
                let node_uuid = stable_node_uuid(ctx.asset_id(), &format!("object/{}", obj.id));

                let mut components = acacia_binary::Table::new();

                // Build the Collider2D component's `shape` table; every other
                // collider field keeps the collider default.
                let collider_fields: Option<Vec<(&str, acacia_binary::Value)>> = match &obj.shape {
                    ObjectShape::Rectangle if obj.width > 0.0 && obj.height > 0.0 => Some(vec![
                        ("shape.type", acacia_binary::Value::String("Box".to_string())),
                        (
                            "shape.half_extents",
                            acacia_binary::Value::Array(vec![
                                acacia_binary::Value::Float(obj.width / 2.0),
                                acacia_binary::Value::Float(obj.height / 2.0),
                            ]),
                        ),
                    ]),
                    ObjectShape::Ellipse if (obj.width - obj.height).abs() < ELLIPSE_CIRCULARITY_TOLERANCE => {
                        Some(vec![
                            ("shape.type", acacia_binary::Value::String("Circle".to_string())),
                            ("shape.radius", acacia_binary::Value::Float(obj.width / 2.0)),
                        ])
                    }
                    ObjectShape::Polygon { points } => Some(vec![
                        ("shape.type", acacia_binary::Value::String("Polygon".to_string())),
                        ("shape.vertices", point_list_value(points)),
                    ]),
                    // An `Edge` collider shape needs at least two points (one segment).
                    ObjectShape::Polyline { points } => {
                        if points.len() >= 2 {
                            Some(vec![
                                ("shape.type", acacia_binary::Value::String("Edge".to_string())),
                                ("shape.points", point_list_value(points)),
                            ])
                        } else {
                            return Err(AssetRegistryError::Import(format!(
                                "object '{}' (id={}) in layer '{}' has a {}-point polyline; Collider2D edges require at least 2 points",
                                obj.name,
                                obj.id,
                                obj_layer.name,
                                points.len()
                            )));
                        }
                    }
                    ObjectShape::Ellipse => {
                        return Err(AssetRegistryError::Import(format!(
                            "object '{}' (id={}) in layer '{}' has a non-circular ellipse ({}, {}), which Collider2D cannot represent",
                            obj.name, obj.id, obj_layer.name, obj.width, obj.height
                        )));
                    }
                    ObjectShape::Point | ObjectShape::Tile { .. } | ObjectShape::Rectangle => None,
                };

                if let Some(fields) = collider_fields {
                    let (collider_key, collider_payload) =
                        stable_component_payload("acacia.physics2d.Collider2D", &fields)
                            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
                    components.insert(collider_key, collider_payload);
                }

                // Object properties are reported with an info-level trace but are not emitted.
                // Layer properties are also not emitted.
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
                        format!("Object{}", obj.id).into()
                    } else {
                        obj.name.as_str().into()
                    },
                    order: obj_node_idx as i32,
                    parent: Some(root_uuid),
                    dimension: Some(acacia_node::engine::node_dimension_as_serialized_key(NodeDimension::D2).into()),
                    transform_3d: None,
                    transform_2d: Some(TransformData2D {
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
                id: stable_node_uuid(ctx.asset_id(), "file"),
                name: source_stem.into(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes,
        };
        let node_bytes = acacia_node::binary::write::write_binary(&node_file)
            .map_err(|err| AssetRegistryError::Import(format!("node file packing failed: {err}")))?;
        fs::write(&node_output_path, &node_bytes)?;

        let primary = ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: <acacia_node::NodeAsset as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path: node_output_path.to_string_lossy().into_owned(),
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

/// Encode Tiled object points as the `[x, y]` array list a Collider2D
/// `shape.vertices` or `shape.points` field holds.
fn point_list_value(points: &[[f64; 2]]) -> acacia_binary::Value {
    acacia_binary::Value::Array(
        points
            .iter()
            .map(|[px, py]| {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(*px), acacia_binary::Value::Float(*py)])
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/tiled_map_importer/mod.rs"]
mod tests;

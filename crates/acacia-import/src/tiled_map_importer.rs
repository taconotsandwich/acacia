//! Tiled map editor `.tmx` / `.tmj` importer.
//!
//! Reads a Tiled map file and emits:
//! - One `.node` TOML file (primary output, type `Node`) with one root node,
//!   one child per tile layer (carrying a `Tilemap` component), and one child
//!   per object in every object layer.
//! - One `Texture` + `TextureAtlas` + N `Sprite` + one `Tileset` per embedded
//!   tileset. External tileset refs emit `AssetId::NIL` for the `Tileset` and
//!   log a warning; full external-tileset parsing is a follow-on.
//! - One `.bin` `TileData` blob per tile layer.
//!
//! # Multi-tileset layers
//!
//! A single Tiled tile layer can reference tiles from multiple embedded
//! tilesets (Mozilla BrowserQuest is a canonical example: `tilesheet` for
//! terrain plus `Mobs` for creatures). For each tile layer, this importer
//! partitions cells by which tileset their GID belongs to and emits one
//! `TileData` + one child Tilemap node per (layer × tileset) pair that has
//! at least one in-range cell. The first tileset keeps its existing
//! `tiledata/{layer_id}` subasset key for backward compatibility with
//! existing scenes; additional tilesets use `tiledata/{layer_id}/{first_gid}`.
//! Child nodes for additional tilesets get a `_ts{first_gid}` suffix on the
//! layer name. External (unresolved) tilesets still emit no per-tileset
//! data; GIDs from such tilesets are treated as empty in every emitted layer.
//!
//! # Flip bits
//!
//! Tiled's top-4 GID bits (bits 28-31) encode flip/rotate flags. This importer
//! masks them off (`gid & 0x0FFF_FFFF`) and treats the remainder as the actual
//! GID. Full flip-bit rendering support is a follow-on.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportContext, ImportOutput, ImportResult, Importer,
};
use acacia_core::AssetId;
use acacia_node::file::{
    NodeData, NodeFile, NodeHeader, NodeSettings, Transform2DData, COMPONENT_FIELDS_FIELD,
};
use acacia_node::NodeDimension;
use uuid::Uuid;

use crate::compression::{format_for_profile, resolve_texture_format, InputColorSpace};
use crate::profile::TextureFormatOverride;
use crate::sprite_settings::SpriteImportSettings;
use crate::tiled_map::{Layer, ObjectShape, TiledMap, TilesetRef};
use crate::tiled_tileset_emit::{
    emit_tiled_tileset_assets, TiledTilesetAssetScope, TiledTilesetTextureSettings,
};

mod tile_layers;

use tile_layers::{emit_tile_layer_data, TilesetInfo};

/// Importer logic version for Tiled maps, participating in the input
/// fingerprint. Bumped `1` -> `2` when the importer started writing the
/// strict-v1 `dimension` key on generated nodes, so dimension-less cached
/// node files reimport.
pub const TILED_MAP_IMPORTER_VERSION: &str = "2";

/// Half a pixel — well below sub-pixel rounding noise in Tiled's JSON/XML output,
/// but tight enough to reject genuine non-circular ellipses.
const ELLIPSE_CIRCULARITY_TOLERANCE: f64 = 0.5;

pub struct TiledMapImporter;

impl Importer for TiledMapImporter {
    fn extensions(&self) -> &[&str] {
        &["tmx", "tmj"]
    }

    fn version(&self) -> &'static str {
        TILED_MAP_IMPORTER_VERSION
    }

    fn input_files_for(&self, source: &Path, _asset_dir: &Path) -> Vec<PathBuf> {
        // Pre-resolve input files for fingerprinting. On failure we return
        // an empty vec; the real `import()` call will surface the error.
        let Ok(text) = fs::read_to_string(source) else {
            return Vec::new();
        };
        let Ok(map) = crate::tiled_map::from_str(&text) else {
            return Vec::new();
        };

        let mut inputs = Vec::new();
        let source_dir = source.parent().unwrap_or(Path::new("."));

        for ts_ref in &map.tilesets {
            match ts_ref {
                TilesetRef::External {
                    source: ts_source, ..
                } => {
                    // Declare the external tileset file as an input dependency.
                    let ts_path = source_dir.join(ts_source);
                    inputs.push(ts_path.clone());
                    // Try to read the external tileset to also record its image.
                    if let Ok(ts_text) = fs::read_to_string(&ts_path) {
                        let ts_dir = ts_path.parent().unwrap_or(Path::new("."));
                        if let Some(img_path) = extract_tileset_image_path(&ts_text, ts_dir) {
                            inputs.push(img_path);
                        }
                    }
                }
                TilesetRef::Embedded { tileset, .. } => {
                    let img_path = source_dir.join(&tileset.image.source);
                    inputs.push(img_path);
                }
            }
        }
        inputs
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        // Step 1: read + parse the map file.
        let text = fs::read_to_string(&source_path)?;

        let map = parse_tiled_map(&text, ext).map_err(|err| {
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

        let source_dir = source_path.parent().unwrap_or(Path::new("."));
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

        // Step 2 & 3: resolve tilesets and emit Tileset+Atlas+Texture per tileset.
        let mut all_outputs: Vec<ImportOutput> = Vec::new();
        let mut tileset_infos: Vec<TilesetInfo> = Vec::new();

        for ts_ref in &map.tilesets {
            match ts_ref {
                TilesetRef::External {
                    first_gid,
                    source: ts_source,
                } => {
                    // External tileset: record the dependency path but emit AssetId::NIL for the
                    // Tileset. Full external-tileset parsing is a follow-on.
                    let ts_path = source_dir.join(ts_source);
                    ctx.add_input_file(ts_path.clone());

                    tracing::warn!(
                        "External tileset '{}' in '{}': full parsing not yet supported; \
                         Tileset will be AssetId::NIL. This is a known limitation — \
                         embed the tileset or use the standalone .tilesetimport importer.",
                        ts_source,
                        source_path.display()
                    );

                    // Try to at least record the image dependency.
                    if let Ok(ts_text) = fs::read_to_string(&ts_path) {
                        let ts_dir = ts_path.parent().unwrap_or(Path::new("."));
                        if let Some(img_path) = extract_tileset_image_path(&ts_text, ts_dir) {
                            ctx.add_input_file(img_path);
                        }
                    }

                    // Emit a placeholder tileset info with tile_count = 0 (meaning "any gid
                    // from this tileset is out-of-range").
                    tileset_infos.push(TilesetInfo {
                        first_gid: *first_gid,
                        tile_count: 0,
                        tileset_id: AssetId::NIL,
                    });
                }
                TilesetRef::Embedded { first_gid, tileset } => {
                    let image_path = source_dir.join(&tileset.image.source);
                    let profile_default = if matches!(
                        ctx.active_profile.texture_format,
                        TextureFormatOverride::Original
                    ) {
                        format_for_profile(&ctx.active_profile.name)
                    } else {
                        ctx.active_profile.texture_format
                    };
                    let sidecar_compression = SpriteImportSettings::load_for_source(&image_path)?
                        .map(|settings| settings.resolve_for_profile(&ctx.active_profile.name))
                        .and_then(|settings| settings.texture.compression);
                    let texture_format = resolve_texture_format(
                        profile_default,
                        profile_default,
                        sidecar_compression,
                    );
                    let emitted = emit_tiled_tileset_assets(
                        ctx,
                        tileset,
                        &image_path,
                        &TiledTilesetAssetScope::map(*first_gid),
                        TiledTilesetTextureSettings {
                            format: texture_format,
                            input_color_space: InputColorSpace::Srgb,
                            stored_color_space: acacia_render2d::sprite_asset::ColorSpace::Srgb,
                            premultiplied: true,
                            pixels_per_unit: 100.0,
                            filter: acacia_render2d::sprite_asset::SpriteFilter::Nearest,
                            wrap: acacia_render2d::sprite_asset::SpriteWrap::Clamp,
                        },
                    )?;
                    all_outputs.extend(emitted.outputs);
                    tileset_infos.push(TilesetInfo {
                        first_gid: *first_gid,
                        tile_count: tileset.tile_count,
                        tileset_id: emitted.tileset_id,
                    });
                }
            }
        }

        let tile_layer_node_infos =
            emit_tile_layer_data(ctx, cache_parent, &map, &tileset_infos, &mut all_outputs)?;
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
            components: toml::Table::new(),
            scripts: toml::Table::new(),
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
                    ("Tileset", toml::Value::String(info.tileset_id.to_string())),
                    (
                        "TileData",
                        toml::Value::String(info.tile_data_id.to_string()),
                    ),
                    ("SizeX", toml::Value::Integer(info.layer_width as i64)),
                    ("SizeY", toml::Value::Integer(info.layer_height as i64)),
                    ("SortLayer", toml::Value::Integer(0)),
                    ("SortOrder", toml::Value::Integer(info.sort_order as i64)),
                ],
            )?;

            let mut components = toml::Table::new();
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
                scripts: toml::Table::new(),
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

                let mut components = toml::Table::new();

                // Build Collider2D component based on shape.
                let collider_fields: Option<Vec<(&str, toml::Value)>> = match &obj.shape {
                    ObjectShape::Rectangle if obj.width > 0.0 && obj.height > 0.0 => Some(vec![
                        ("shape", toml::Value::String("box".to_string())),
                        (
                            "half_extents",
                            toml::Value::Array(vec![
                                toml::Value::Float(obj.width / 2.0),
                                toml::Value::Float(obj.height / 2.0),
                            ]),
                        ),
                    ]),
                    ObjectShape::Ellipse
                        if (obj.width - obj.height).abs() < ELLIPSE_CIRCULARITY_TOLERANCE =>
                    {
                        Some(vec![
                            ("shape", toml::Value::String("circle".to_string())),
                            ("radius", toml::Value::Float(obj.width / 2.0)),
                        ])
                    }
                    ObjectShape::Polygon { points } => {
                        let verts = toml::Value::Array(
                            points
                                .iter()
                                .map(|[px, py]| {
                                    toml::Value::Array(vec![
                                        toml::Value::Float(*px),
                                        toml::Value::Float(*py),
                                    ])
                                })
                                .collect(),
                        );
                        Some(vec![
                            ("shape", toml::Value::String("polygon".to_string())),
                            ("vertices", verts),
                        ])
                    }
                    ObjectShape::Polyline { points } => {
                        if points.len() == 2 {
                            let a = &points[0];
                            let b = &points[1];
                            Some(vec![
                                ("shape", toml::Value::String("edge".to_string())),
                                (
                                    "a",
                                    toml::Value::Array(vec![
                                        toml::Value::Float(a[0]),
                                        toml::Value::Float(a[1]),
                                    ]),
                                ),
                                (
                                    "b",
                                    toml::Value::Array(vec![
                                        toml::Value::Float(b[0]),
                                        toml::Value::Float(b[1]),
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
                            let verts = toml::Value::Array(
                                points
                                    .iter()
                                    .map(|[px, py]| {
                                        toml::Value::Array(vec![
                                            toml::Value::Float(*px),
                                            toml::Value::Float(*py),
                                        ])
                                    })
                                    .collect(),
                            );
                            Some(vec![
                                ("shape", toml::Value::String("polygon".to_string())),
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
                    scripts: toml::Table::new(),
                    refs: Default::default(),
                    instance: None,
                    overrides: None,
                });
                obj_node_idx += 1;
            }
        }

        // Step 6: Serialize the NodeFile.
        let node_file = NodeFile {
            header: NodeHeader {
                id: stable_node_uuid(ctx.asset_id, "file"),
                name: source_stem.to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes,
        };
        let node_toml = toml::to_string_pretty(&node_file).map_err(|err| {
            AssetRegistryError::Import(format!("node file serialization failed: {err}"))
        })?;
        let node_output_path = cache_parent.join(format!("{}.node", ctx.asset_id));
        fs::write(&node_output_path, node_toml.as_bytes())?;
        let node_hash = hash_bytes(node_toml.as_bytes());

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

        Ok(ImportResult {
            output_path: node_output_path.to_string_lossy().to_string(),
            output_hash: node_hash,
            dependencies: Vec::new(),
            outputs,
        })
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
    fields: &[(&str, toml::Value)],
) -> Result<(String, toml::Value), AssetRegistryError> {
    let key = DescriptorKey::new(component_key)
        .map_err(|err| AssetRegistryError::Import(format!("invalid component key: {err}")))?;
    let mut encoded_fields = toml::Table::new();
    for (field_path, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = toml::Table::new();
    payload.insert(
        COMPONENT_FIELDS_FIELD.to_string(),
        toml::Value::Table(encoded_fields),
    );
    Ok((key.descriptor_id().to_string(), toml::Value::Table(payload)))
}

/// Attempt to extract the image path from a standalone `.tsj` or `.tsx`
/// tileset file without fully parsing it.  Used by `input_files_for` so the
/// pipeline fingerprint covers tileset images.
fn extract_tileset_image_path(text: &str, tileset_dir: &Path) -> Option<PathBuf> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        // TSJ: look for "image": "path"
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let img = v.get("image")?.as_str()?;
        Some(tileset_dir.join(img))
    } else {
        // TSX (XML): look for <image source="path"/>
        let needle = "source=\"";
        let start = text.find(needle)? + needle.len();
        let end = text[start..].find('"')? + start;
        Some(tileset_dir.join(&text[start..end]))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;

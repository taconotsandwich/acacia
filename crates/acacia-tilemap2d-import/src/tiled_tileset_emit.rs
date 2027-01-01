use std::collections::HashMap;
use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportOutput, TextureFormatOverride};
use acacia_core::{AssetId, FilterMode, TextureColorSpace, TextureWrapMode};
use acacia_import_core::typed::write_output;
use acacia_import_support::compression::{AtexBakeOptions, bake_atex_texture};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, emit_sprite_outputs_with_prefix, encode_stored};
use acacia_import_support::sprite_slicing::SpriteEmission;
use acacia_tilemap::tileset::{
    StoredTileCollision2D, StoredTileDef2D, StoredTileNavigation2D, StoredTileOccluder2D, StoredTileset2D,
    TileAnimationFrame,
};
use acacia_tilemap_core::{DEFAULT_AUTO_TILE_WEIGHT, StoredAutoTile, StoredAutoTileSet, StoredAutoTileTerrain};
use glam::Vec2;

use crate::scene_tiles::{SceneTile, store_scene_tiles};
use crate::tiled_map::{ObjectShape, PropertyValue};
use crate::tiled_tileset::{TileDef, TiledTileset, resolve_image_dimensions};
use crate::tileset_importer::{emit_companion_normal_texture, find_companion_normal_image};

#[derive(Debug, Clone)]
pub(crate) struct TiledTilesetAssetScope {
    texture_fragment: Option<String>,
    normal_texture_fragment: String,
    atlas_fragment: String,
    tileset_fragment: String,
    sprite_fragment_prefix: String,
    first_tile_id: u32,
}

impl TiledTilesetAssetScope {
    pub(crate) fn standalone() -> Self {
        Self {
            texture_fragment: None,
            normal_texture_fragment: "normal_atlas.acaciadata".to_string(),
            atlas_fragment: "atlas.acaciadata".to_string(),
            tileset_fragment: "tileset.acaciadata".to_string(),
            sprite_fragment_prefix: "sprite".to_string(),
            first_tile_id: 0,
        }
    }

    pub(crate) fn map(first_gid: u32) -> Self {
        Self {
            texture_fragment: Some(format!("texture/{first_gid}.acaciadata")),
            normal_texture_fragment: format!("normal_texture/{first_gid}.acaciadata"),
            atlas_fragment: format!("atlas/{first_gid}.acaciadata"),
            tileset_fragment: format!("tileset/{first_gid}.acaciadata"),
            sprite_fragment_prefix: format!("sprite/{first_gid}"),
            first_tile_id: first_gid,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TiledTilesetTextureSettings {
    pub(crate) format: TextureFormatOverride,
    pub(crate) color_space: TextureColorSpace,
    pub(crate) premultiplied: bool,
    pub(crate) pixels_per_unit: f32,
    pub(crate) filter: FilterMode,
    pub(crate) wrap: TextureWrapMode,
}

pub(crate) struct EmittedTiledTilesetAssets {
    pub(crate) outputs: Vec<ImportOutput>,
    pub(crate) tileset_id: AssetId,
    pub(crate) tile_count: u32,
}

struct AssetIds {
    texture_id: AssetId,
    texture_fragment: Option<String>,
    atlas_id: AssetId,
    atlas_fragment: String,
    tileset_id: AssetId,
    tileset_fragment: String,
}

pub(crate) fn emit_tiled_tileset_assets(
    ctx: &ImportExecuteRequest,
    tileset: &TiledTileset,
    image_path: &Path,
    normal_image_override: Option<&Path>,
    scene_tiles: &[SceneTile],
    scope: &TiledTilesetAssetScope,
    texture: TiledTilesetTextureSettings,
) -> Result<EmittedTiledTilesetAssets, AssetRegistryError> {
    let image_bytes = fs::read(image_path).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to read tileset image '{}': {error}",
            image_path.display()
        ))
    })?;
    let image = image::load_from_memory(&image_bytes).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to decode tileset image '{}': {error}",
            image_path.display()
        ))
    })?;
    let rgba = image.to_rgba8();
    let (image_width, image_height) = rgba.dimensions();
    let tileset = resolve_image_dimensions(tileset, image_width, image_height)
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;

    let ids = asset_ids(ctx, scope)?;

    let texture_output = emit_texture(ctx, &ids, rgba.into_raw(), image_width, image_height, texture)?;

    let companion_normal = normal_image_override
        .map(Path::to_path_buf)
        .or_else(|| find_companion_normal_image(image_path));
    let normal_emitted = match companion_normal.as_deref() {
        Some(normal_path) => Some(emit_companion_normal_texture(
            ctx,
            normal_path,
            &scope.normal_texture_fragment,
            texture.format,
        )?),
        None => None,
    };
    let normal_atlas_id = normal_emitted.as_ref().map(|(id, _)| *id);

    let emissions = slice_tileset_into_emissions(&tileset, scope);
    let common = StoredSpriteCommon {
        pixels_per_unit: texture.pixels_per_unit,
        color_space: texture.color_space,
        premultiplied: texture.premultiplied,
        filter: texture.filter,
        wrap: texture.wrap,
        normal_map: normal_atlas_id,
    };
    let mut sprite_outputs = emit_sprite_outputs_with_prefix(
        ctx,
        ids.texture_id,
        &ids.atlas_fragment,
        &scope.sprite_fragment_prefix,
        image_width,
        image_height,
        &emissions,
        &common,
    )?;

    let mut stored = build_stored_tileset(&tileset, ids.atlas_id, normal_atlas_id);
    let scenes = store_scene_tiles(ctx, scene_tiles, 0..tileset.tile_count, &mut stored)?;
    let tileset_output = emit_tileset(ctx, &tileset, &ids, stored, scenes)?;

    let mut outputs = Vec::with_capacity(sprite_outputs.len() + 2 + usize::from(normal_emitted.is_some()));
    outputs.push(texture_output);
    if let Some((_, normal_output)) = normal_emitted {
        outputs.push(normal_output);
    }
    outputs.append(&mut sprite_outputs);
    outputs.push(tileset_output);

    Ok(EmittedTiledTilesetAssets {
        outputs,
        tileset_id: ids.tileset_id,
        tile_count: tileset.tile_count,
    })
}

fn asset_ids(ctx: &ImportExecuteRequest, scope: &TiledTilesetAssetScope) -> Result<AssetIds, AssetRegistryError> {
    let texture_id = match scope.texture_fragment.as_deref() {
        Some(fragment) => ctx.subasset_id(fragment)?,
        None => ctx.asset_id(),
    };
    Ok(AssetIds {
        texture_id,
        texture_fragment: scope.texture_fragment.clone(),
        atlas_id: ctx.subasset_id(&scope.atlas_fragment)?,
        atlas_fragment: scope.atlas_fragment.clone(),
        tileset_id: ctx.subasset_id(&scope.tileset_fragment)?,
        tileset_fragment: scope.tileset_fragment.clone(),
    })
}

fn emit_texture(
    ctx: &ImportExecuteRequest,
    ids: &AssetIds,
    rgba_bytes: Vec<u8>,
    width: u32,
    height: u32,
    settings: TiledTilesetTextureSettings,
) -> Result<ImportOutput, AssetRegistryError> {
    let baked = bake_atex_texture(
        rgba_bytes,
        width,
        height,
        AtexBakeOptions {
            max_size: u32::MAX,
            generate_mips: false,
            format: settings.format,
            premultiply: settings.premultiplied,
            input_space: settings.color_space,
        },
    )
    .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
    write_output(
        ctx,
        ids.texture_id,
        ids.texture_fragment.clone(),
        <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
        &baked.atex,
        Vec::new(),
    )
}

fn slice_tileset_into_emissions(tileset: &TiledTileset, scope: &TiledTilesetAssetScope) -> Vec<SpriteEmission> {
    (0..tileset.tile_count)
        .map(|local_id| {
            let column = local_id % tileset.columns;
            let row = local_id / tileset.columns;
            let x = tileset.margin + column * (tileset.tile_width + tileset.spacing);
            let y = tileset.margin + row * (tileset.tile_height + tileset.spacing);
            let display_id = scope.first_tile_id + local_id;

            SpriteEmission {
                id_basis: display_id.to_string(),
                name: format!("tile/{display_id}"),
                rect: acacia_core::engine::rect_between(
                    Vec2::new(x as f32, y as f32),
                    Vec2::new((x + tileset.tile_width) as f32, (y + tileset.tile_height) as f32),
                ),
                trim_rect: None,
                pivot: Vec2::new(0.5, 0.5),
                border: None,
                mesh: None,
                physics: None,
            }
        })
        .collect()
}

fn emit_tileset(
    ctx: &ImportExecuteRequest,
    tileset: &TiledTileset,
    ids: &AssetIds,
    stored: StoredTileset2D,
    scenes: Vec<AssetId>,
) -> Result<ImportOutput, AssetRegistryError> {
    let serialized = encode_stored(&stored).map_err(|error| {
        AssetRegistryError::Import(format!("failed to serialize Tiled tileset '{}': {error}", tileset.name))
    })?;
    let mut deps = vec![ids.atlas_id];
    if let Some(normal_id) = stored.normal_atlas {
        deps.push(normal_id);
    }
    deps.extend(scenes);
    write_output(
        ctx,
        ids.tileset_id,
        Some(ids.tileset_fragment.clone()),
        <acacia_tilemap::Tileset2D as acacia_core::Asset>::TYPE_NAME,
        &serialized,
        deps,
    )
}

fn build_stored_tileset(tileset: &TiledTileset, atlas_id: AssetId, normal_atlas: Option<AssetId>) -> StoredTileset2D {
    let tile_defs: HashMap<u32, &TileDef> = tileset.tiles.iter().map(|tile| (tile.id, tile)).collect();
    let auto_tile_sets = build_stored_auto_tile_sets(tileset);
    let tile_auto_tiles = build_stored_tile_auto_tiles(tileset, &tile_defs);
    let tiles = (0..tileset.tile_count)
        .map(|local_id| {
            let column = local_id % tileset.columns;
            let row = local_id / tileset.columns;
            let x = tileset.margin + column * (tileset.tile_width + tileset.spacing);
            let y = tileset.margin + row * (tileset.tile_height + tileset.spacing);
            let tile = tile_defs.get(&local_id);

            StoredTileDef2D {
                sprite_rect: acacia_core::engine::rect_between(
                    Vec2::new(x as f32, y as f32),
                    Vec2::new((x + tileset.tile_width) as f32, (y + tileset.tile_height) as f32),
                ),
                anchor: None,
                navigation: tile.and_then(|tile| stored_navigation(tile)),
                occluder: tile.and_then(|tile| stored_occluder(tile)),
                collision: tile.and_then(|tile| {
                    tile.collision
                        .iter()
                        .find(|object| !matches!(object.class.as_str(), "navigation" | "occluder"))
                        .and_then(|object| stored_collision(local_id, object, tileset.tile_width, tileset.tile_height))
                }),
                properties: tile
                    .map(|tile| {
                        tile.properties
                            .iter()
                            .map(|(name, value)| (name.clone(), property_value_to_value(value)))
                            .collect()
                    })
                    .unwrap_or_default(),
                animation: tile
                    .map(|tile| {
                        tile.animation
                            .iter()
                            .map(|frame| TileAnimationFrame {
                                tile_id: frame.tile_id,
                                duration_secs: frame.duration_ms as f32 / 1000.0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                auto_tile: tile_auto_tiles.get(&local_id).cloned(),
                scene: None,
                draw: true,
            }
        })
        .collect();

    StoredTileset2D {
        atlas: atlas_id,
        normal_atlas,
        tile_size: [tileset.tile_width, tileset.tile_height],
        tiles,
        auto_tile_sets,
    }
}

fn build_stored_auto_tile_sets(tileset: &TiledTileset) -> Vec<StoredAutoTileSet> {
    tileset
        .wang_sets
        .iter()
        .map(|set| StoredAutoTileSet {
            name: set.name.clone(),
            mode: set.mode,
            terrains: set
                .colors
                .iter()
                .map(|color| {
                    let srgb = color.color.to_color();
                    StoredAutoTileTerrain {
                        name: color.name.clone(),
                        color: [srgb.r(), srgb.g(), srgb.b(), srgb.a()],
                    }
                })
                .collect(),
            transforms: tileset.transformations,
        })
        .collect()
}

/// Maps Tiled's clockwise `[Top, TopRight, Right, BottomRight, Bottom,
/// BottomLeft, Left, TopLeft]` Wang indices into Acacia's 4-sided peering
/// order `[E, N, W, S, NE, NW, SW, SE]`.
const TILED_WANG_TO_ACACIA_PEERING: [usize; 8] = [2, 0, 6, 4, 1, 7, 5, 3];

fn build_stored_tile_auto_tiles(
    tileset: &TiledTileset,
    tile_defs: &HashMap<u32, &TileDef>,
) -> HashMap<u32, StoredAutoTile> {
    let mut assigned: HashMap<u32, (usize, StoredAutoTile)> = HashMap::new();
    for (set_index, set) in tileset.wang_sets.iter().enumerate() {
        for wang_tile in &set.tiles {
            if let Some(&(first_set_index, _)) = assigned.get(&wang_tile.tile_id) {
                if first_set_index != set_index {
                    let kept_name = &tileset.wang_sets[first_set_index].name;
                    tracing::warn!(
                        tile_id = wang_tile.tile_id,
                        kept_set = kept_name.as_str(),
                        ignored_set = set.name.as_str(),
                        "Tiled tile {} belongs to multiple Wang sets ('{}' and '{}'); keeping '{}'",
                        wang_tile.tile_id,
                        kept_name,
                        set.name,
                        kept_name,
                    );
                }
                continue;
            }
            let peering = TILED_WANG_TO_ACACIA_PEERING
                .iter()
                .map(|&tiled_slot| {
                    let raw = wang_tile.wang_id[tiled_slot];
                    if raw == 0 { -1_i16 } else { i16::from(raw - 1) }
                })
                .collect();
            let weight = tile_defs
                .get(&wang_tile.tile_id)
                .map_or(DEFAULT_AUTO_TILE_WEIGHT, |tile| tile.probability);
            assigned.insert(
                wang_tile.tile_id,
                (
                    set_index,
                    StoredAutoTile {
                        set: set_index as u32,
                        terrain: None,
                        peering,
                        above: None,
                        below: None,
                        weight,
                    },
                ),
            );
        }
    }
    assigned
        .into_iter()
        .map(|(id, (_, auto_tile))| (id, auto_tile))
        .collect()
}

fn stored_navigation(tile: &TileDef) -> Option<StoredTileNavigation2D> {
    let polygons = object_polygons_by_class(tile, "navigation");
    (!polygons.is_empty()).then_some(StoredTileNavigation2D::Polygons { polygons, area: 0 })
}

fn stored_occluder(tile: &TileDef) -> Option<StoredTileOccluder2D> {
    let polygons = object_polygons_by_class(tile, "occluder");
    (!polygons.is_empty()).then_some(StoredTileOccluder2D::Polygons { polygons })
}

fn object_polygons_by_class(tile: &TileDef, class: &str) -> Vec<Vec<[f32; 2]>> {
    tile.collision
        .iter()
        .filter(|object| object.class == class)
        .filter_map(|object| {
            let points = match &object.shape {
                ObjectShape::Rectangle if object.width > 0.0 && object.height > 0.0 => vec![
                    [0.0, 0.0],
                    [object.width, 0.0],
                    [object.width, object.height],
                    [0.0, object.height],
                ],
                ObjectShape::Polygon { points } if points.len() >= 3 => points.clone(),
                _ => {
                    tracing::warn!(
                        "Tile id={}: {class} shape {:?} is not supported; skipping",
                        tile.id,
                        object.shape
                    );
                    return None;
                }
            };
            let (sin, cos) = object.rotation.to_radians().sin_cos();
            Some(
                points
                    .into_iter()
                    .map(|[x, y]| {
                        [
                            (object.x + x * cos - y * sin) as f32,
                            (object.y + x * sin + y * cos) as f32,
                        ]
                    })
                    .collect(),
            )
        })
        .collect()
}

fn stored_collision(
    local_id: u32,
    object: &crate::tiled_map::TiledObject,
    tile_width: u32,
    tile_height: u32,
) -> Option<StoredTileCollision2D> {
    match &object.shape {
        ObjectShape::Rectangle => {
            let is_full = object.x.abs() < 0.5
                && object.y.abs() < 0.5
                && (object.width - tile_width as f64).abs() < 0.5
                && (object.height - tile_height as f64).abs() < 0.5;
            if is_full {
                Some(StoredTileCollision2D::Full)
            } else {
                let x0 = object.x as f32;
                let y0 = object.y as f32;
                let x1 = (object.x + object.width) as f32;
                let y1 = (object.y + object.height) as f32;
                Some(StoredTileCollision2D::Shape {
                    points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
                })
            }
        }
        ObjectShape::Polygon { points } | ObjectShape::Polyline { points } => Some(StoredTileCollision2D::Shape {
            points: points
                .iter()
                .map(|[x, y]| [(object.x + x) as f32, (object.y + y) as f32])
                .collect(),
        }),
        ObjectShape::Ellipse | ObjectShape::Point | ObjectShape::Tile { .. } => {
            tracing::warn!(
                "Tile id={local_id}: collision shape {:?} is not supported; skipping",
                object.shape
            );
            None
        }
    }
}

fn property_value_to_value(value: &PropertyValue) -> acacia_binary::Value {
    match value {
        PropertyValue::String(value) | PropertyValue::File(value) | PropertyValue::Color(value) => {
            acacia_binary::Value::String(value.clone())
        }
        PropertyValue::Int(value) => acacia_binary::Value::Integer(*value),
        PropertyValue::Float(value) => acacia_binary::Value::Float(*value),
        PropertyValue::Bool(value) => acacia_binary::Value::Boolean(*value),
        PropertyValue::Object(value) => acacia_binary::Value::Integer(*value as i64),
    }
}

#[cfg(test)]
#[path = "tests/tiled_tileset_emit/mod.rs"]
mod tests;

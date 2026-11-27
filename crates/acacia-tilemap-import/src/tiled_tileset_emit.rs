use std::collections::HashMap;
use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_render2d::rect2::Rect2;
use acacia_render2d::sprite_asset::{
    ColorSpace, SpriteFilter, SpriteWrap, StoredAtlasEntry, StoredSprite, StoredSpriteMesh,
    StoredTextureAtlas,
};
use acacia_tilemap::tileset::{
    StoredTileCollision, StoredTileDef, StoredTileNavigation, StoredTileset, TileAnimationFrame,
};
use glam::Vec2;

use crate::tiled_map::{ObjectShape, PropertyValue};
use crate::tiled_tileset::{TileDef, TiledTileset, resolve_image_dimensions};
use acacia_asset::TextureFormatOverride;
use acacia_import_support::compression::{
    ATEX_MAGIC, ATEX_V1, InputColorSpace, compress_mip, premultiply_srgb_bytes,
};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, encode_stored};
use acacia_import_support::sprite_slicing::SpriteEmission;

#[derive(Debug, Clone)]
pub(crate) struct TiledTilesetAssetScope {
    texture_fragment: Option<String>,
    atlas_fragment: String,
    tileset_fragment: String,
    sprite_fragment_prefix: String,
    first_tile_id: u32,
}

impl TiledTilesetAssetScope {
    pub(crate) fn standalone() -> Self {
        Self {
            texture_fragment: None,
            atlas_fragment: "atlas.acaciadata".to_string(),
            tileset_fragment: "tileset.acaciadata".to_string(),
            sprite_fragment_prefix: "sprite".to_string(),
            first_tile_id: 0,
        }
    }

    pub(crate) fn map(first_gid: u32) -> Self {
        Self {
            texture_fragment: Some(format!("texture/{first_gid}.acaciadata")),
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
    pub(crate) input_color_space: InputColorSpace,
    pub(crate) stored_color_space: ColorSpace,
    pub(crate) premultiplied: bool,
    pub(crate) pixels_per_unit: f32,
    pub(crate) filter: SpriteFilter,
    pub(crate) wrap: SpriteWrap,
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
    let primary_output = ctx.output_path(ctx.asset_id());
    let output_dir = Path::new(&primary_output)
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("cache path has no parent".to_string()))?;
    fs::create_dir_all(output_dir)?;

    let texture_output = emit_texture(
        ctx,
        &ids,
        rgba.into_raw(),
        image_width,
        image_height,
        texture,
    )?;

    let emissions = slice_tileset_into_emissions(&tileset, scope);
    let common = StoredSpriteCommon {
        pixels_per_unit: texture.pixels_per_unit,
        color_space: texture.stored_color_space,
        premultiplied: texture.premultiplied,
        filter: texture.filter,
        wrap: texture.wrap,
        normal_map: None,
    };
    let mut sprite_outputs = emit_sprite_outputs(
        ctx,
        &ids,
        scope,
        [image_width, image_height],
        &emissions,
        &common,
    )?;

    let tileset_output = emit_tileset(
        ctx,
        &tileset,
        &ids,
        build_stored_tileset(&tileset, ids.atlas_id),
    )?;

    let mut outputs = Vec::with_capacity(sprite_outputs.len() + 2);
    outputs.push(texture_output);
    outputs.append(&mut sprite_outputs);
    outputs.push(tileset_output);

    Ok(EmittedTiledTilesetAssets {
        outputs,
        tileset_id: ids.tileset_id,
        tile_count: tileset.tile_count,
    })
}

fn asset_ids(
    ctx: &ImportExecuteRequest,
    scope: &TiledTilesetAssetScope,
) -> Result<AssetIds, AssetRegistryError> {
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
    let working_bytes = if settings.premultiplied {
        let mut bytes = rgba_bytes;
        premultiply_srgb_bytes(&mut bytes);
        bytes
    } else {
        rgba_bytes
    };
    let mip = compress_mip(
        &working_bytes,
        width,
        height,
        settings.format,
        settings.input_color_space,
    )
    .map_err(AssetRegistryError::Import)?;

    let output_path = ctx.output_path(ids.texture_id);
    let mut data = Vec::new();
    data.extend_from_slice(ATEX_MAGIC);
    data.extend_from_slice(&ATEX_V1.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&mip.format.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&(mip.data.len() as u32).to_le_bytes());
    data.extend_from_slice(&mip.data);
    fs::write(&output_path, data)?;
    Ok(ImportOutput {
        asset_id: ids.texture_id,
        subasset: ids.texture_fragment.clone(),
        type_name: <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path,
        dependencies: Vec::new(),
    })
}

fn slice_tileset_into_emissions(
    tileset: &TiledTileset,
    scope: &TiledTilesetAssetScope,
) -> Vec<SpriteEmission> {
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
                rect: Rect2::new(
                    Vec2::new(x as f32, y as f32),
                    Vec2::new(
                        (x + tileset.tile_width) as f32,
                        (y + tileset.tile_height) as f32,
                    ),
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

fn emit_sprite_outputs(
    ctx: &ImportExecuteRequest,
    ids: &AssetIds,
    scope: &TiledTilesetAssetScope,
    image_size: [u32; 2],
    emissions: &[SpriteEmission],
    common: &StoredSpriteCommon,
) -> Result<Vec<ImportOutput>, AssetRegistryError> {
    let [width, height] = image_size;
    let mut outputs = Vec::with_capacity(emissions.len() + 1);
    let mut atlas_entries = Vec::with_capacity(emissions.len());

    for emission in emissions {
        let fragment = format!(
            "{}/{}.acaciadata",
            scope.sprite_fragment_prefix, emission.id_basis
        );
        let sprite_id = ctx.subasset_id(&fragment)?;
        let stored = StoredSprite {
            atlas: ids.atlas_id,
            rect: emission.rect,
            trim_rect: emission.trim_rect,
            pivot: [emission.pivot.x, emission.pivot.y],
            pixels_per_unit: common.pixels_per_unit,
            border: emission.border,
            mesh: emission.mesh.as_ref().map(|mesh| StoredSpriteMesh {
                vertices: mesh.vertices.clone(),
                uvs: mesh.uvs.clone(),
                indices: mesh.indices.clone(),
            }),
            physics_shape: emission.physics.clone(),
            normal_map: common.normal_map,
            color_space: common.color_space,
            premultiplied: common.premultiplied,
            filter: common.filter,
            wrap: common.wrap,
        };
        let serialized = encode_stored(&stored).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to serialize sprite '{}': {error}",
                emission.name
            ))
        })?;
        let output_path = ctx.output_path(sprite_id);
        fs::write(&output_path, &serialized)?;

        outputs.push(ImportOutput {
            asset_id: sprite_id,
            subasset: Some(fragment),
            type_name: <acacia_render2d::Sprite as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path,
            dependencies: vec![ids.atlas_id],
        });
        atlas_entries.push(StoredAtlasEntry {
            name: emission.name.clone(),
            sprite_id,
            rect: emission.rect,
            pivot: [emission.pivot.x, emission.pivot.y],
        });
    }

    let atlas = StoredTextureAtlas {
        texture: ids.texture_id,
        width,
        height,
        key: String::new(),
        sprites: atlas_entries,
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    let serialized = encode_stored(&atlas).map_err(|error| {
        AssetRegistryError::Import(format!("failed to serialize atlas: {error}"))
    })?;
    let output_path = ctx.output_path(ids.atlas_id);
    fs::write(&output_path, &serialized)?;
    outputs.push(ImportOutput {
        asset_id: ids.atlas_id,
        subasset: Some(ids.atlas_fragment.clone()),
        type_name: <acacia_render2d::TextureAtlas as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path,
        dependencies: vec![ids.texture_id],
    });

    Ok(outputs)
}

fn emit_tileset(
    ctx: &ImportExecuteRequest,
    tileset: &TiledTileset,
    ids: &AssetIds,
    stored: StoredTileset,
) -> Result<ImportOutput, AssetRegistryError> {
    let serialized = encode_stored(&stored).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to serialize Tiled tileset '{}': {error}",
            tileset.name
        ))
    })?;
    let output_path = ctx.output_path(ids.tileset_id);
    fs::write(&output_path, &serialized)?;

    Ok(ImportOutput {
        asset_id: ids.tileset_id,
        subasset: Some(ids.tileset_fragment.clone()),
        type_name: <acacia_tilemap::Tileset as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path,
        dependencies: vec![ids.atlas_id],
    })
}

fn build_stored_tileset(tileset: &TiledTileset, atlas_id: AssetId) -> StoredTileset {
    let tile_defs: HashMap<u32, &TileDef> =
        tileset.tiles.iter().map(|tile| (tile.id, tile)).collect();
    let tiles = (0..tileset.tile_count)
        .map(|local_id| {
            let column = local_id % tileset.columns;
            let row = local_id / tileset.columns;
            let x = tileset.margin + column * (tileset.tile_width + tileset.spacing);
            let y = tileset.margin + row * (tileset.tile_height + tileset.spacing);
            let tile = tile_defs.get(&local_id);

            StoredTileDef {
                sprite_rect: Rect2::new(
                    Vec2::new(x as f32, y as f32),
                    Vec2::new(
                        (x + tileset.tile_width) as f32,
                        (y + tileset.tile_height) as f32,
                    ),
                ),
                anchor: None,
                navigation: tile.and_then(|tile| stored_navigation(tile)),
                collision: tile.and_then(|tile| {
                    tile.collision
                        .iter()
                        .find(|object| object.class != "navigation")
                        .and_then(|object| {
                            stored_collision(
                                local_id,
                                object,
                                tileset.tile_width,
                                tileset.tile_height,
                            )
                        })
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
            }
        })
        .collect();

    StoredTileset {
        atlas: atlas_id,
        tile_size: [tileset.tile_width, tileset.tile_height],
        tiles,
    }
}

fn stored_navigation(tile: &TileDef) -> Option<StoredTileNavigation> {
    let polygons: Vec<Vec<[f32; 2]>> = tile
        .collision
        .iter()
        .filter(|object| object.class == "navigation")
        .filter_map(|object| {
            let points = match &object.shape {
                ObjectShape::Rectangle => vec![
                    [0.0, 0.0],
                    [object.width, 0.0],
                    [object.width, object.height],
                    [0.0, object.height],
                ],
                ObjectShape::Polygon { points } => points.clone(),
                _ => {
                    tracing::warn!(
                        "Tile id={}: navigation shape {:?} is not supported; skipping",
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
        .collect();
    (!polygons.is_empty()).then_some(StoredTileNavigation::Polygons { polygons, area: 0 })
}

fn stored_collision(
    local_id: u32,
    object: &crate::tiled_map::TiledObject,
    tile_width: u32,
    tile_height: u32,
) -> Option<StoredTileCollision> {
    match &object.shape {
        ObjectShape::Rectangle => {
            let is_full = object.x.abs() < 0.5
                && object.y.abs() < 0.5
                && (object.width - tile_width as f64).abs() < 0.5
                && (object.height - tile_height as f64).abs() < 0.5;
            if is_full {
                Some(StoredTileCollision::Full)
            } else {
                let x0 = object.x as f32;
                let y0 = object.y as f32;
                let x1 = (object.x + object.width) as f32;
                let y1 = (object.y + object.height) as f32;
                Some(StoredTileCollision::Shape {
                    points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
                })
            }
        }
        ObjectShape::Polygon { points } | ObjectShape::Polyline { points } => {
            Some(StoredTileCollision::Shape {
                points: points
                    .iter()
                    .map(|[x, y]| [(object.x + x) as f32, (object.y + y) as f32])
                    .collect(),
            })
        }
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

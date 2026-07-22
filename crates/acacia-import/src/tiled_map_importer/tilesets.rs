use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportContext, ImportOutput};

use crate::tiled_map::{TiledMap, TilesetRef};
use crate::tiled_tileset::TiledTileset;
use crate::tiled_tileset_emit::{
    emit_tiled_tileset_assets, TiledTilesetAssetScope, TiledTilesetTextureSettings,
};
use acacia_asset::profile::TextureFormatOverride;
use acacia_import_support::compression::{
    format_for_profile, resolve_texture_format, InputColorSpace,
};
use acacia_import_support::sprite_settings::SpriteImportSettings;

use super::tile_layers::TilesetInfo;

pub(super) fn fingerprint_inputs(map_path: &Path, map: &TiledMap) -> Vec<PathBuf> {
    let map_dir = map_path.parent().unwrap_or(Path::new("."));
    let mut inputs = Vec::new();

    for reference in &map.tilesets {
        match reference {
            TilesetRef::Embedded { tileset, .. } => {
                push_unique(&mut inputs, map_dir.join(&tileset.image.source));
            }
            TilesetRef::External { source, .. } => {
                let metadata_path = map_dir.join(source);
                push_unique(&mut inputs, metadata_path.clone());
                let Ok(metadata) = fs::read_to_string(&metadata_path) else {
                    continue;
                };
                let Ok(tileset) = crate::tiled_tileset::from_str(&metadata) else {
                    continue;
                };
                let image_path = metadata_path
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(tileset.image.source);
                push_unique(&mut inputs, image_path);
            }
        }
    }

    inputs
}

pub(super) fn emit(
    ctx: &mut ImportContext,
    map_path: &Path,
    map: &TiledMap,
) -> Result<(Vec<ImportOutput>, Vec<TilesetInfo>), AssetRegistryError> {
    let map_dir = map_path.parent().unwrap_or(Path::new("."));
    let mut outputs = Vec::new();
    let mut infos = Vec::with_capacity(map.tilesets.len());

    for reference in &map.tilesets {
        match reference {
            TilesetRef::Embedded { first_gid, tileset } => {
                let image_path = map_dir.join(&tileset.image.source);
                emit_one(
                    ctx,
                    *first_gid,
                    tileset,
                    &image_path,
                    &mut outputs,
                    &mut infos,
                )?;
            }
            TilesetRef::External { first_gid, source } => {
                let metadata_path = map_dir.join(source);
                ctx.add_fingerprint_input(metadata_path.clone());
                let metadata = fs::read_to_string(&metadata_path).map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "failed to read external Tiled tileset '{}': {error}",
                        metadata_path.display()
                    ))
                })?;
                let tileset = crate::tiled_tileset::from_str(&metadata).map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "failed to parse external Tiled tileset '{}': {error}",
                        metadata_path.display()
                    ))
                })?;
                let image_path = metadata_path
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(&tileset.image.source);
                emit_one(
                    ctx,
                    *first_gid,
                    &tileset,
                    &image_path,
                    &mut outputs,
                    &mut infos,
                )?;
            }
        }
    }

    Ok((outputs, infos))
}

fn emit_one(
    ctx: &mut ImportContext,
    first_gid: u32,
    tileset: &TiledTileset,
    image_path: &Path,
    outputs: &mut Vec<ImportOutput>,
    infos: &mut Vec<TilesetInfo>,
) -> Result<(), AssetRegistryError> {
    let texture = texture_settings(ctx, image_path)?;
    let emitted = emit_tiled_tileset_assets(
        ctx,
        tileset,
        image_path,
        &TiledTilesetAssetScope::map(first_gid),
        texture,
    )?;
    outputs.extend(emitted.outputs);
    infos.push(TilesetInfo {
        first_gid,
        tile_count: emitted.tile_count,
        tileset_id: emitted.tileset_id,
    });
    Ok(())
}

fn texture_settings(
    ctx: &ImportContext,
    image_path: &Path,
) -> Result<TiledTilesetTextureSettings, AssetRegistryError> {
    let profile_default = if matches!(
        ctx.active_profile.texture_format,
        TextureFormatOverride::Original
    ) {
        format_for_profile(&ctx.active_profile.name)
    } else {
        ctx.active_profile.texture_format
    };
    let sidecar_compression = SpriteImportSettings::load_for_source(image_path)?
        .map(|settings| settings.resolve_for_profile(&ctx.active_profile.name))
        .and_then(|settings| settings.texture.compression);

    Ok(TiledTilesetTextureSettings {
        format: resolve_texture_format(profile_default, profile_default, sidecar_compression),
        input_color_space: InputColorSpace::Srgb,
        stored_color_space: acacia_render2d::sprite_asset::ColorSpace::Srgb,
        premultiplied: true,
        pixels_per_unit: 100.0,
        filter: acacia_render2d::sprite_asset::SpriteFilter::Nearest,
        wrap: acacia_render2d::sprite_asset::SpriteWrap::Clamp,
    })
}

fn push_unique(inputs: &mut Vec<PathBuf>, path: PathBuf) {
    if !inputs.contains(&path) {
        inputs.push(path);
    }
}

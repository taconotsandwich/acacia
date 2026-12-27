use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportOutput};

use crate::tiled_map::{TiledMap, TilesetRef};
use crate::tiled_tileset::TiledTileset;
use crate::tiled_tileset_emit::{TiledTilesetAssetScope, TiledTilesetTextureSettings, emit_tiled_tileset_assets};
use crate::tileset_importer::find_companion_normal_image;
use acacia_core::{FilterMode, TextureColorSpace, TextureWrapMode};

use super::tile_layers::TilesetInfo;

pub(super) fn source_inputs(map_path: &Path, map: &TiledMap) -> Vec<PathBuf> {
    let map_dir = map_path.parent().unwrap_or(Path::new("."));
    let mut inputs = Vec::new();

    for reference in &map.tilesets {
        match reference {
            TilesetRef::Embedded { tileset, .. } => {
                let image_path = map_dir.join(&tileset.image.source);
                if let Some(normal_path) = find_companion_normal_image(&image_path) {
                    push_unique(&mut inputs, normal_path);
                }
                push_unique(&mut inputs, image_path);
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
                if let Some(normal_path) = find_companion_normal_image(&image_path) {
                    push_unique(&mut inputs, normal_path);
                }
                push_unique(&mut inputs, image_path);
            }
        }
    }

    inputs
}

pub(super) fn emit(
    ctx: &ImportExecuteRequest,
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
                emit_one(ctx, *first_gid, tileset, &image_path, &mut outputs, &mut infos)?;
            }
            TilesetRef::External { first_gid, source } => {
                let metadata_path = map_dir.join(source);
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
                emit_one(ctx, *first_gid, &tileset, &image_path, &mut outputs, &mut infos)?;
            }
        }
    }

    Ok((outputs, infos))
}

fn emit_one(
    ctx: &ImportExecuteRequest,
    first_gid: u32,
    tileset: &TiledTileset,
    image_path: &Path,
    outputs: &mut Vec<ImportOutput>,
    infos: &mut Vec<TilesetInfo>,
) -> Result<(), AssetRegistryError> {
    let texture = texture_settings(ctx);
    let emitted = emit_tiled_tileset_assets(
        ctx,
        tileset,
        image_path,
        None,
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

/// Fixed texture baseline for the tilesets a map owns.
///
/// A Tiled map's tilesets are embedded in the map or referenced as sibling
/// `.tsj`/`.tsx` metadata; neither is an acacia `.tilesetimport` descriptor, so
/// there is no author-visible `[texture]` table to inherit from here. Every
/// field below — colour space, premultiplication, filter, wrap and
/// `pixels_per_unit` alike — is that same fixed baseline.
fn texture_settings(ctx: &ImportExecuteRequest) -> TiledTilesetTextureSettings {
    TiledTilesetTextureSettings {
        format: ctx.target().texture_format(),
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        pixels_per_unit: acacia_render2d::DEFAULT_PIXELS_PER_UNIT,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    }
}

fn push_unique(inputs: &mut Vec<PathBuf>, path: PathBuf) {
    if !inputs.contains(&path) {
        inputs.push(path);
    }
}

use std::collections::BTreeSet;

use acacia_asset::{ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_import_support::compression::{
    bake_atex_texture, target_texture_format, AtexBakeOptions,
};
use acacia_import_support::sprite_emit::{emit_sprite_outputs, encode_stored};
use acacia_import_support::sprite_slicing::SpriteEmission;
use acacia_render2d::Rect2;
use acacia_tilemap::tileset::{StoredTileDef, StoredTileset};
use acacia_tilemap::{TileCell, TileData};
use glam::Vec2;

use super::{input_color_space, sprite_common, write_file};
use crate::emit::derived_asset_id;
use crate::{AsepriteDocument, AsepriteError, AsepriteImportSettings, TilemapCel, Tileset};

mod animation;

pub(super) use animation::emit_tilemap_animations;

#[derive(Debug, Clone, Copy)]
pub(in crate::emit) struct EmittedTilemapFrame {
    pub(in crate::emit) layer: usize,
    pub(in crate::emit) frame: usize,
    pub(in crate::emit) asset_id: AssetId,
    pub(in crate::emit) width: u32,
    pub(in crate::emit) height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct BakedDiagonalVariant {
    source_tile: u32,
    flip_x: bool,
    flip_y: bool,
}

#[derive(Debug, Default)]
pub(super) struct NativeTilesetPlan {
    diagonal_variants: Vec<BakedDiagonalVariant>,
}

impl NativeTilesetPlan {
    fn emitted_tile_count(&self, tileset: &Tileset) -> Result<u32, AsepriteError> {
        let variant_count = u32::try_from(self.diagonal_variants.len()).map_err(|_| {
            AsepriteError::Import(format!(
                "tileset {} has too many baked diagonal variants",
                tileset.id
            ))
        })?;
        tileset
            .tile_count
            .checked_add(variant_count)
            .ok_or_else(|| {
                AsepriteError::Import(format!(
                    "tileset {} tile count overflows after baking diagonal variants",
                    tileset.id
                ))
            })
    }

    fn baked_tile_id(
        &self,
        tileset: &Tileset,
        variant: BakedDiagonalVariant,
    ) -> Result<u32, AsepriteError> {
        let index = self
            .diagonal_variants
            .binary_search(&variant)
            .map_err(|_| {
                AsepriteError::Import(format!(
                    "tileset {} is missing a required baked diagonal variant",
                    tileset.id
                ))
            })?;
        let index = u32::try_from(index).map_err(|_| {
            AsepriteError::Import(format!(
                "tileset {} baked diagonal variant index does not fit u32",
                tileset.id
            ))
        })?;
        tileset.tile_count.checked_add(index).ok_or_else(|| {
            AsepriteError::Import(format!(
                "tileset {} baked diagonal tile id overflows u32",
                tileset.id
            ))
        })
    }
}

struct NativeTilesetSheet {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    rows_per_column: u32,
}

impl NativeTilesetSheet {
    fn tile_rect(&self, tile: u32, tile_width: u32, tile_height: u32) -> Rect2 {
        let column = tile / self.rows_per_column;
        let row = tile % self.rows_per_column;
        let x = column * tile_width;
        let y = row * tile_height;
        Rect2::new(
            Vec2::new(x as f32, y as f32),
            Vec2::new((x + tile_width) as f32, (y + tile_height) as f32),
        )
    }
}

pub(super) fn plan_native_tilesets(
    document: &AsepriteDocument,
) -> Result<Vec<NativeTilesetPlan>, AsepriteError> {
    let mut variants = (0..document.tilesets.len())
        .map(|_| BTreeSet::new())
        .collect::<Vec<BTreeSet<BakedDiagonalVariant>>>();
    for (layer_index, layer) in document.layers.iter().enumerate() {
        let crate::LayerKind::Tilemap { tileset_id } = layer.kind else {
            continue;
        };
        let tileset_index = document
            .tilesets
            .iter()
            .position(|tileset| tileset.id == tileset_id)
            .ok_or_else(|| AsepriteError::Import(format!("missing tileset id {tileset_id}")))?;
        let tileset = &document.tilesets[tileset_index];
        if tileset.tile_width == tileset.tile_height {
            continue;
        }
        for frame in 0..document.frames.len() {
            let Some(tilemap) = crate::composite::resolved_tilemap(document, frame, layer_index)?
            else {
                continue;
            };
            validate_tilemap_cell_count(tilemap, layer_index, frame)?;
            for cell in &tilemap.cells {
                if cell.tile_id == 0 || !cell.diagonal_flip {
                    continue;
                }
                if cell.tile_id >= tileset.tile_count {
                    return Err(AsepriteError::Import(format!(
                        "tilemap layer {layer_index} frame {frame} references tile {} outside tileset {} count {}",
                        cell.tile_id, tileset.id, tileset.tile_count
                    )));
                }
                variants[tileset_index].insert(BakedDiagonalVariant {
                    source_tile: cell.tile_id,
                    flip_x: cell.flip_x,
                    flip_y: cell.flip_y,
                });
            }
        }
    }
    let plans = variants
        .into_iter()
        .map(|variants| NativeTilesetPlan {
            diagonal_variants: variants.into_iter().collect(),
        })
        .collect::<Vec<_>>();
    for (tileset, plan) in document.tilesets.iter().zip(&plans) {
        plan.emitted_tile_count(tileset)?;
    }
    Ok(plans)
}

pub(super) fn emit_tilemaps(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    tileset_plans: &[NativeTilesetPlan],
) -> Result<(Vec<ImportOutput>, Vec<EmittedTilemapFrame>), AsepriteError> {
    let mut outputs = Vec::new();
    let mut emitted = Vec::new();
    for (layer_index, layer) in document.layers.iter().enumerate() {
        let crate::LayerKind::Tilemap { tileset_id } = layer.kind else {
            continue;
        };
        let tileset_index = document
            .tilesets
            .iter()
            .position(|tileset| tileset.id == tileset_id)
            .ok_or_else(|| AsepriteError::Import(format!("missing tileset id {tileset_id}")))?;
        let tileset = &document.tilesets[tileset_index];
        let tileset_plan = tileset_plans.get(tileset_index).ok_or_else(|| {
            AsepriteError::Import(format!("missing native plan for tileset {tileset_id}"))
        })?;
        if !tileset.empty_tile_is_zero {
            return Err(AsepriteError::Import(format!(
                "tileset {} does not use the current zero-empty tile representation",
                tileset.id
            )));
        }
        for frame in 0..document.frames.len() {
            let tilemap = crate::composite::resolved_tilemap(document, frame, layer_index)?;
            let (width, height, cells) = if let Some(tilemap) = tilemap {
                let cells =
                    canonical_tilemap_cells(tilemap, tileset, tileset_plan, layer_index, frame)?;
                (tilemap.width, tilemap.height, cells)
            } else {
                (0, 0, Vec::new())
            };
            let bytes = TileData::from_tiles(cells).to_bytes();
            let fragment = format!("tilemap/{layer_index:04}/frame/{frame:04}.acaciadata");
            let asset_id = derived_asset_id(ctx, &fragment)?;
            let path = ctx.output_path(asset_id);
            write_file(&path, &bytes)?;
            outputs.push(ImportOutput {
                asset_id,
                subasset: Some(fragment),
                type_name: <TileData as acacia_core::Asset>::TYPE_NAME.to_string(),
                output_path: path,
                dependencies: Vec::new(),
            });
            emitted.push(EmittedTilemapFrame {
                layer: layer_index,
                frame,
                asset_id,
                width,
                height,
            });
        }
    }
    Ok((outputs, emitted))
}

fn validate_tilemap_cell_count(
    tilemap: &TilemapCel,
    layer: usize,
    frame: usize,
) -> Result<(), AsepriteError> {
    let expected = u64::from(tilemap.width) * u64::from(tilemap.height);
    let actual = u64::try_from(tilemap.cells.len()).map_err(|_| {
        AsepriteError::Import(format!(
            "tilemap layer {layer} frame {frame} cell count does not fit u64"
        ))
    })?;
    if actual != expected {
        return Err(AsepriteError::Import(format!(
            "tilemap layer {layer} frame {frame} has {actual} cells for dimensions {}x{}",
            tilemap.width, tilemap.height
        )));
    }
    Ok(())
}

fn canonical_tilemap_cells(
    tilemap: &TilemapCel,
    tileset: &Tileset,
    plan: &NativeTilesetPlan,
    layer: usize,
    frame: usize,
) -> Result<Vec<TileCell>, AsepriteError> {
    validate_tilemap_cell_count(tilemap, layer, frame)?;
    let row_width = usize::try_from(tilemap.width).map_err(|_| {
        AsepriteError::Import(format!(
            "tilemap layer {layer} frame {frame} width does not fit usize"
        ))
    })?;
    let mut cells = Vec::with_capacity(tilemap.cells.len());
    for source_y in (0..tilemap.height).rev() {
        let row_start =
            usize::try_from(u64::from(source_y) * u64::from(tilemap.width)).map_err(|_| {
                AsepriteError::Import(format!(
                    "tilemap layer {layer} frame {frame} row offset does not fit usize"
                ))
            })?;
        for cell in &tilemap.cells[row_start..row_start + row_width] {
            if cell.tile_id == 0 {
                cells.push(TileCell::EMPTY);
                continue;
            }
            if cell.tile_id >= tileset.tile_count {
                return Err(AsepriteError::Import(format!(
                    "tilemap layer {layer} frame {frame} references tile {} outside tileset {} count {}",
                    cell.tile_id, tileset.id, tileset.tile_count
                )));
            }
            if tileset.tile_width != tileset.tile_height && cell.diagonal_flip {
                let tile_id = plan.baked_tile_id(
                    tileset,
                    BakedDiagonalVariant {
                        source_tile: cell.tile_id,
                        flip_x: cell.flip_x,
                        flip_y: cell.flip_y,
                    },
                )?;
                cells.push(TileCell::new(tile_id));
            } else {
                cells.push(TileCell::transformed(
                    cell.tile_id,
                    cell.flip_x,
                    cell.flip_y,
                    cell.diagonal_flip,
                ));
            }
        }
    }
    Ok(cells)
}

pub(super) fn emit_tilesets(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
    plans: &[NativeTilesetPlan],
) -> Result<(Vec<ImportOutput>, Vec<AssetId>), AsepriteError> {
    if plans.len() != document.tilesets.len() {
        return Err(AsepriteError::Import(format!(
            "native tileset plan count {} does not match document tileset count {}",
            plans.len(),
            document.tilesets.len()
        )));
    }
    let mut outputs = Vec::new();
    let mut ids = Vec::with_capacity(document.tilesets.len());
    for (index, (tileset, plan)) in document.tilesets.iter().zip(plans).enumerate() {
        let image = tileset.image.as_ref().ok_or_else(|| {
            AsepriteError::Import(format!("tileset {} has no resolved image", tileset.id))
        })?;
        let source = crate::composite::decode_image(document, 0, image, false)?;
        let mut sheet =
            build_native_tileset_sheet(&source, tileset, plan, ctx.target().max_texture_size())?;
        let texture_fragment = format!("tileset/{index:04}/texture.acaciadata");
        let texture_id = derived_asset_id(ctx, &texture_fragment)?;
        let rgba = std::mem::take(&mut sheet.rgba);
        let baked = bake_atex_texture(
            rgba,
            sheet.width,
            sheet.height,
            AtexBakeOptions {
                max_size: ctx.target().max_texture_size(),
                generate_mips: settings.generate_mips,
                format: target_texture_format(ctx.target()),
                premultiply: settings.premultiply,
                input_space: input_color_space(settings.color_space),
            },
        )
        .map_err(AsepriteError::Import)?;
        if baked.width != sheet.width || baked.height != sheet.height {
            return Err(AsepriteError::Import(format!(
                "tileset {} native sheet was unexpectedly resized",
                tileset.id
            )));
        }
        let texture_path = ctx.output_path(texture_id);
        write_file(&texture_path, &baked.atex)?;
        outputs.push(ImportOutput {
            asset_id: texture_id,
            subasset: Some(texture_fragment),
            type_name: "acacia.image.texture".to_string(),
            output_path: texture_path,
            dependencies: Vec::new(),
        });

        let tile_width = u32::from(tileset.tile_width);
        let tile_height = u32::from(tileset.tile_height);
        let emitted_tile_count = plan.emitted_tile_count(tileset)?;
        let emissions = (0..emitted_tile_count)
            .map(|tile| {
                let (id_basis, name) = if tile < tileset.tile_count {
                    (
                        format!("tileset/{index:04}/tile/{tile:08}"),
                        format!("{}:{tile}", tileset.name),
                    )
                } else {
                    let variant_index = (tile - tileset.tile_count) as usize;
                    let variant = plan.diagonal_variants[variant_index];
                    (
                        format!(
                            "tileset/{index:04}/diagonal/{:08}/{}/{}",
                            variant.source_tile,
                            u8::from(variant.flip_x),
                            u8::from(variant.flip_y)
                        ),
                        format!(
                            "{}:{}:diagonal:{}:{}",
                            tileset.name,
                            variant.source_tile,
                            u8::from(variant.flip_x),
                            u8::from(variant.flip_y)
                        ),
                    )
                };
                SpriteEmission {
                    id_basis,
                    name,
                    rect: sheet.tile_rect(tile, tile_width, tile_height),
                    trim_rect: None,
                    pivot: Vec2::splat(0.5),
                    border: None,
                    mesh: None,
                    physics: None,
                }
            })
            .collect::<Vec<_>>();
        let atlas_fragment = format!("tileset/{index:04}/atlas.acaciadata");
        outputs.extend(
            emit_sprite_outputs(
                ctx,
                texture_id,
                &atlas_fragment,
                sheet.width,
                sheet.height,
                &emissions,
                &sprite_common(settings),
            )
            .map_err(|error| AsepriteError::Import(error.to_string()))?,
        );
        let stored = StoredTileset {
            atlas: derived_asset_id(ctx, &atlas_fragment)?,
            tile_size: [tile_width, tile_height],
            tiles: (0..emitted_tile_count)
                .map(|tile| StoredTileDef {
                    sprite_rect: sheet.tile_rect(tile, tile_width, tile_height),
                    anchor: None,
                    collision: None,
                    properties: Default::default(),
                    animation: Vec::new(),
                })
                .collect(),
        };
        let bytes = encode_stored(&stored).map_err(|error| {
            AsepriteError::Import(format!(
                "tileset {} serialization failed: {error}",
                tileset.id
            ))
        })?;
        let fragment = format!("tileset/{index:04}.acaciadata");
        let asset_id = derived_asset_id(ctx, &fragment)?;
        let path = ctx.output_path(asset_id);
        write_file(&path, &bytes)?;
        outputs.push(ImportOutput {
            asset_id,
            subasset: Some(fragment),
            type_name: <acacia_tilemap::Tileset as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path: path,
            dependencies: vec![stored.atlas],
        });
        ids.push(asset_id);
    }
    Ok((outputs, ids))
}

fn build_native_tileset_sheet(
    source: &[u8],
    tileset: &Tileset,
    plan: &NativeTilesetPlan,
    max_texture_size: u32,
) -> Result<NativeTilesetSheet, AsepriteError> {
    let tile_width = u32::from(tileset.tile_width);
    let tile_height = u32::from(tileset.tile_height);
    let source_height = tile_height.checked_mul(tileset.tile_count).ok_or_else(|| {
        AsepriteError::Import(format!(
            "tileset {} source height overflows u32",
            tileset.id
        ))
    })?;
    let expected_source_len = rgba_len(tile_width, source_height, tileset.id)?;
    if source.len() != expected_source_len {
        return Err(AsepriteError::Import(format!(
            "tileset {} decoded image has {} bytes, expected {expected_source_len}",
            tileset.id,
            source.len()
        )));
    }
    let max_rows = max_texture_size / tile_height;
    let max_columns = max_texture_size / tile_width;
    if max_rows == 0 || max_columns == 0 {
        return Err(AsepriteError::Import(format!(
            "tileset {} tile size {}x{} exceeds the {} pixel texture limit",
            tileset.id, tile_width, tile_height, max_texture_size
        )));
    }
    let emitted_tile_count = plan.emitted_tile_count(tileset)?;
    let capacity = u64::from(max_rows) * u64::from(max_columns);
    if u64::from(emitted_tile_count) > capacity {
        return Err(AsepriteError::Import(format!(
            "tileset {} needs {emitted_tile_count} native tiles but the texture limit holds {capacity}",
            tileset.id
        )));
    }
    let rows_per_column = emitted_tile_count.min(max_rows);
    let columns = emitted_tile_count.div_ceil(rows_per_column);
    let width = columns.checked_mul(tile_width).ok_or_else(|| {
        AsepriteError::Import(format!("tileset {} sheet width overflows u32", tileset.id))
    })?;
    let height = rows_per_column.checked_mul(tile_height).ok_or_else(|| {
        AsepriteError::Import(format!("tileset {} sheet height overflows u32", tileset.id))
    })?;
    let mut sheet = NativeTilesetSheet {
        rgba: vec![0; rgba_len(width, height, tileset.id)?],
        width,
        height,
        rows_per_column,
    };
    for tile in 0..tileset.tile_count {
        let pixels = source_tile_pixels(source, tile_width, tile_height, tile, tileset.id)?;
        write_sheet_tile(&mut sheet, tile, tile_width, tile_height, &pixels)?;
    }
    for (index, variant) in plan.diagonal_variants.iter().copied().enumerate() {
        let source_pixels = source_tile_pixels(
            source,
            tile_width,
            tile_height,
            variant.source_tile,
            tileset.id,
        )?;
        let pixels = bake_diagonal_tile(
            &source_pixels,
            tile_width,
            tile_height,
            variant.flip_x,
            variant.flip_y,
        );
        let index = u32::try_from(index).map_err(|_| {
            AsepriteError::Import(format!(
                "tileset {} baked diagonal variant index does not fit u32",
                tileset.id
            ))
        })?;
        let tile = tileset.tile_count.checked_add(index).ok_or_else(|| {
            AsepriteError::Import(format!(
                "tileset {} baked diagonal tile id overflows u32",
                tileset.id
            ))
        })?;
        write_sheet_tile(&mut sheet, tile, tile_width, tile_height, &pixels)?;
    }
    Ok(sheet)
}

fn rgba_len(width: u32, height: u32, tileset_id: u32) -> Result<usize, AsepriteError> {
    usize::try_from(u64::from(width) * u64::from(height) * 4).map_err(|_| {
        AsepriteError::Import(format!(
            "tileset {tileset_id} RGBA byte length does not fit usize"
        ))
    })
}

fn source_tile_pixels(
    source: &[u8],
    tile_width: u32,
    tile_height: u32,
    tile: u32,
    tileset_id: u32,
) -> Result<Vec<u8>, AsepriteError> {
    let tile_len = rgba_len(tile_width, tile_height, tileset_id)?;
    let start = usize::try_from(u64::from(tile) * tile_len as u64).map_err(|_| {
        AsepriteError::Import(format!(
            "tileset {tileset_id} tile {tile} byte offset does not fit usize"
        ))
    })?;
    let end = start.checked_add(tile_len).ok_or_else(|| {
        AsepriteError::Import(format!(
            "tileset {tileset_id} tile {tile} byte range overflows usize"
        ))
    })?;
    source
        .get(start..end)
        .map(|bytes| bytes.to_vec())
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "tileset {tileset_id} tile {tile} pixels are outside the decoded image"
            ))
        })
}

fn write_sheet_tile(
    sheet: &mut NativeTilesetSheet,
    tile: u32,
    tile_width: u32,
    tile_height: u32,
    pixels: &[u8],
) -> Result<(), AsepriteError> {
    let expected = usize::try_from(u64::from(tile_width) * u64::from(tile_height) * 4)
        .map_err(|_| AsepriteError::Import("native tile byte length does not fit usize".into()))?;
    if pixels.len() != expected {
        return Err(AsepriteError::Import(format!(
            "native tile has {} bytes, expected {expected}",
            pixels.len()
        )));
    }
    let column = tile / sheet.rows_per_column;
    let row = tile % sheet.rows_per_column;
    let destination_x = column * tile_width;
    let destination_y = row * tile_height;
    let row_bytes = usize::try_from(u64::from(tile_width) * 4)
        .map_err(|_| AsepriteError::Import("native tile row does not fit usize".into()))?;
    for y in 0..tile_height {
        let source_start = y as usize * row_bytes;
        let destination_start = usize::try_from(
            (u64::from(destination_y + y) * u64::from(sheet.width) + u64::from(destination_x)) * 4,
        )
        .map_err(|_| AsepriteError::Import("native sheet offset does not fit usize".into()))?;
        sheet.rgba[destination_start..destination_start + row_bytes]
            .copy_from_slice(&pixels[source_start..source_start + row_bytes]);
    }
    Ok(())
}

fn bake_diagonal_tile(
    source: &[u8],
    width: u32,
    height: u32,
    flip_x: bool,
    flip_y: bool,
) -> Vec<u8> {
    let mut output = vec![0; (u64::from(width) * u64::from(height) * 4) as usize];
    let diagonal_size = width.min(height);
    for output_y in 0..height {
        for output_x in 0..width {
            let mut source_x = if flip_x {
                width - 1 - output_x
            } else {
                output_x
            };
            let mut source_y = if flip_y {
                height - 1 - output_y
            } else {
                output_y
            };
            std::mem::swap(&mut source_x, &mut source_y);
            if source_x >= diagonal_size || source_y >= diagonal_size {
                continue;
            }
            let source_index = ((source_y * width + source_x) * 4) as usize;
            let output_index = ((output_y * width + output_x) * 4) as usize;
            output[output_index..output_index + 4]
                .copy_from_slice(&source[source_index..source_index + 4]);
        }
    }
    output
}

#[cfg(test)]
#[path = "../../tests/emit/assets/tilemaps/mod.rs"]
mod tests;

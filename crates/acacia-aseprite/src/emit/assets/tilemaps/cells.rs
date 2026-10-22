use acacia_tilemap::{RectInt, TileCell};
use glam::IVec2;

use super::{BakedDiagonalVariant, NativeTilesetPlan};
use crate::{AsepriteError, TilemapCel, Tileset};

/// A frame's cells as tile-data bounds with their min cell at the origin.
pub(super) fn tilemap_bounds(
    width: u32,
    height: u32,
    layer: usize,
    frame: usize,
) -> Result<RectInt, AsepriteError> {
    match (i32::try_from(width), i32::try_from(height)) {
        (Ok(width), Ok(height)) => Ok(RectInt::new(IVec2::ZERO, IVec2::new(width, height))),
        _ => Err(AsepriteError::Import(format!(
            "tilemap layer {layer} frame {frame} is {width}x{height} cells, too many for TileData"
        ))),
    }
}

pub(super) fn validate_tilemap_cell_count(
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

pub(super) fn canonical_tilemap_cells(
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

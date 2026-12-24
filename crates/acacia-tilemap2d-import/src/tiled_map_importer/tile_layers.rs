use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_core::Color32;
use acacia_core::RectInt;
use acacia_import_core::typed::write_output;
use acacia_tilemap::tile_data::{TileCell2D, TileData2D};
use acacia_tilemap::tilemap::TilemapProjection;
use glam::IVec2;

use crate::tiled_map::{Layer, Orientation, TileLayer, TiledMap};

const GID_TILE_MASK: u32 = 0x0FFF_FFFF;
const GID_FLIP_HORIZONTAL: u32 = 0x8000_0000;
const GID_FLIP_VERTICAL: u32 = 0x4000_0000;
const GID_FLIP_DIAGONAL: u32 = 0x2000_0000;

pub(super) struct TilesetInfo {
    pub(super) first_gid: u32,
    pub(super) tile_count: u32,
    pub(super) tileset_id: AssetId,
}

pub(super) struct TileLayerNodeInfo {
    pub(super) node_name: String,
    pub(super) node_fragment: String,
    pub(super) offset_x: f64,
    pub(super) offset_y: f64,
    pub(super) tile_data_id: AssetId,
    pub(super) tileset_id: AssetId,
    pub(super) sort_order: i16,
    pub(super) projection: TilemapProjection,
    pub(super) tint_color: Option<Color32>,
}

pub(super) fn emit_tile_layer_data(
    ctx: &ImportExecuteRequest,
    map: &TiledMap,
    projection: TilemapProjection,
    tileset_infos: &[TilesetInfo],
    all_outputs: &mut Vec<ImportOutput>,
) -> Result<Vec<TileLayerNodeInfo>, AssetRegistryError> {
    let mut tile_layer_node_infos: Vec<TileLayerNodeInfo> = Vec::new();
    let mut layer_sort_idx = 0i16;

    for (layer_idx, layer) in map.layers.iter().enumerate() {
        if let Layer::Tile(tile_layer) = layer {
            for raw_gid in tile_layer.data.iter().copied() {
                let gid = raw_gid & GID_TILE_MASK;
                if gid == 0 {
                    continue;
                }
                let resolved = tileset_infos
                    .iter()
                    .any(|tileset| gid >= tileset.first_gid && gid - tileset.first_gid < tileset.tile_count);
                if !resolved {
                    return Err(AssetRegistryError::Import(format!(
                        "layer '{}' contains unresolved tile GID {gid}",
                        tile_layer.name
                    )));
                }
            }

            // For each tileset, build the partition of cells whose GID
            // falls inside that tileset's range. Empty cells (raw_gid==0)
            // and cells that belong to a different tileset map to None
            // for this tileset's slice.
            let cell_count = tile_layer.data.len();
            let mut emitted_for_layer = 0usize;
            for ts in tileset_infos {
                // Empty tilesets contribute no tile range.
                if ts.tile_count == 0 {
                    continue;
                }

                let mut tiles: Vec<TileCell2D> = Vec::with_capacity(cell_count);
                let mut hits = 0usize;

                // Orthogonal maps reverse Tiled's top-first rows for the
                // engine's +Y-up grid. The runtime isometric projection
                // already maps increasing grid rows down-screen, so those
                // rows retain their authored order.
                let layer_w = tile_layer.width as usize;
                let layer_h = tile_layer.height as usize;
                for output_row in 0..layer_h {
                    let source_row = source_row_for_output(map.orientation, layer_h, output_row);
                    let base = source_row * layer_w;
                    for &raw_gid in &tile_layer.data[base..base + layer_w] {
                        let gid = raw_gid & GID_TILE_MASK;
                        if gid == 0 {
                            tiles.push(TileCell2D::EMPTY);
                            continue;
                        }

                        // GIDs below this tileset's first_gid belong to a
                        // different (earlier) tileset.
                        if gid < ts.first_gid {
                            tiles.push(TileCell2D::EMPTY);
                            continue;
                        }

                        let local = gid - ts.first_gid;
                        if local >= ts.tile_count {
                            // Belongs to a later tileset (or no tileset).
                            tiles.push(TileCell2D::EMPTY);
                            continue;
                        }

                        tiles.push(TileCell2D::transformed(
                            local,
                            raw_gid & GID_FLIP_HORIZONTAL != 0,
                            raw_gid & GID_FLIP_VERTICAL != 0,
                            raw_gid & GID_FLIP_DIAGONAL != 0,
                        ));
                        hits += 1;
                    }
                }

                if hits == 0 {
                    // No cells from this layer landed in this tileset.
                    // Skip emission entirely.
                    continue;
                }

                let subasset_key = format!("tile_data/{}/{}.acaciadata", tile_layer.id, ts.first_gid);
                let tile_data_id = ctx.subasset_id(&subasset_key)?;

                let tile_data = TileData2D::new(layer_bounds(tile_layer)?, tiles)
                    .map_err(|error| AssetRegistryError::Import(format!("layer '{}': {error}", tile_layer.name)))?;
                let bytes = acacia_tilemap::engine::tilemap2d::tile_data_2d_to_bytes(&tile_data)
                    .map_err(|error| AssetRegistryError::Import(format!("layer '{}': {error}", tile_layer.name)))?;

                all_outputs.push(write_output(
                    ctx,
                    tile_data_id,
                    Some(subasset_key),
                    <acacia_tilemap::TileData2D as acacia_core::Asset>::TYPE_NAME,
                    &bytes,
                    Vec::new(),
                )?);

                let node_name = format!("{}_ts{}", tile_layer.name, ts.first_gid);
                let node_fragment = format!("tile_layer/{layer_idx}/ts{}", ts.first_gid);

                tile_layer_node_infos.push(TileLayerNodeInfo {
                    node_name,
                    node_fragment,
                    offset_x: tile_layer.offset_x,
                    offset_y: tile_layer.offset_y,
                    tile_data_id,
                    tileset_id: ts.tileset_id,
                    sort_order: layer_sort_idx,
                    projection,
                    tint_color: tile_layer.tint_color,
                });
                layer_sort_idx = layer_sort_idx.saturating_add(1);
                emitted_for_layer += 1;
            }

            debug_assert!(emitted_for_layer > 0 || tile_layer.data.iter().all(|gid| gid & GID_TILE_MASK == 0));
        }
        // Object layers do not influence sort_order; the existing
        // single-tileset behavior incremented for every layer (including
        // object layers), but downstream callers only read sort_order
        // from emitted Tilemap children, so an object layer contributing
        // no sort step is observationally equivalent.
    }

    Ok(tile_layer_node_infos)
}

pub(super) fn projection_for_orientation(orientation: Orientation) -> Result<TilemapProjection, AssetRegistryError> {
    match orientation {
        Orientation::Orthogonal => Ok(TilemapProjection::Orthogonal),
        Orientation::Isometric => Ok(TilemapProjection::Isometric),
        Orientation::Staggered => Err(AssetRegistryError::Import(
            "staggered Tiled maps are not supported".to_string(),
        )),
        Orientation::Hexagonal => Err(AssetRegistryError::Import(
            "hexagonal Tiled maps are not supported".to_string(),
        )),
    }
}

/// The layer's cells as tile-data bounds with their min cell at the origin.
fn layer_bounds(layer: &TileLayer) -> Result<RectInt, AssetRegistryError> {
    match (i32::try_from(layer.width), i32::try_from(layer.height)) {
        (Ok(width), Ok(height)) => Ok(RectInt::new(IVec2::ZERO, IVec2::new(width, height))),
        _ => Err(AssetRegistryError::Import(format!(
            "layer '{}' is {}x{} cells, more than tile data can hold",
            layer.name, layer.width, layer.height
        ))),
    }
}

fn source_row_for_output(orientation: Orientation, height: usize, output_row: usize) -> usize {
    match orientation {
        Orientation::Orthogonal => height - 1 - output_row,
        Orientation::Isometric | Orientation::Staggered | Orientation::Hexagonal => output_row,
    }
}

#[cfg(test)]
#[path = "../tests/tiled_map_importer/tile_layers/mod.rs"]
mod tests;

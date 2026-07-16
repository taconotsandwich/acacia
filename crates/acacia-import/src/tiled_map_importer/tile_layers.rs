use std::fs;
use std::path::Path;

use acacia_asset::{hash_bytes, AssetRegistryError, ImportContext, ImportOutput};
use acacia_core::AssetId;
use acacia_tilemap::tile_data::TileData;
use acacia_tilemap::tilemap::Projection;

use crate::tiled_map::{Layer, Orientation, TiledMap};

pub(super) struct TilesetInfo {
    pub(super) first_gid: u32,
    pub(super) tile_count: u32,
    pub(super) tileset_id: AssetId,
}

pub(super) struct TileLayerNodeInfo {
    pub(super) node_name: String,
    pub(super) node_fragment: String,
    pub(super) layer_width: u32,
    pub(super) layer_height: u32,
    pub(super) offset_x: f64,
    pub(super) offset_y: f64,
    pub(super) tile_data_id: AssetId,
    pub(super) tileset_id: AssetId,
    pub(super) sort_order: i16,
    pub(super) projection: Projection,
}

pub(super) fn emit_tile_layer_data(
    ctx: &ImportContext,
    cache_parent: &Path,
    map: &TiledMap,
    projection: Projection,
    tileset_infos: &[TilesetInfo],
    all_outputs: &mut Vec<ImportOutput>,
) -> Result<Vec<TileLayerNodeInfo>, AssetRegistryError> {
    let mut tile_layer_node_infos: Vec<TileLayerNodeInfo> = Vec::new();
    let mut layer_sort_idx = 0i16;

    for (layer_idx, layer) in map.layers.iter().enumerate() {
        if let Layer::Tile(tile_layer) = layer {
            // For each tileset, build the partition of cells whose GID
            // falls inside that tileset's range. Empty cells (raw_gid==0)
            // and cells that belong to a different tileset map to None
            // for this tileset's slice.
            let cell_count = tile_layer.data.len();
            let mut emitted_for_layer = 0usize;
            for (ts_idx, ts) in tileset_infos.iter().enumerate() {
                // Empty tilesets contribute no tile range.
                if ts.tile_count == 0 {
                    continue;
                }

                let is_first_tileset = ts_idx == 0;
                let mut tiles: Vec<Option<u16>> = Vec::with_capacity(cell_count);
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
                        if raw_gid == 0 {
                            tiles.push(None);
                            continue;
                        }
                        // Mask off Tiled flip bits (bits 28–31). Full
                        // flip-bit rendering support is a follow-on.
                        let gid = raw_gid & 0x0FFF_FFFF;

                        // GIDs below this tileset's first_gid belong to a
                        // different (earlier) tileset.
                        if gid < ts.first_gid {
                            tiles.push(None);
                            continue;
                        }

                        let local = gid - ts.first_gid;
                        if local >= ts.tile_count {
                            // Belongs to a later tileset (or no tileset).
                            tiles.push(None);
                            continue;
                        }

                        let local_u16 = local as u16;
                        if local_u16 == acacia_tilemap::tile_data::EMPTY_TILE {
                            tracing::warn!(
                                "Layer '{}': local tile id {local_u16:#x} collides with the EMPTY_TILE \
                                 sentinel; treating as empty",
                                tile_layer.name
                            );
                            tiles.push(None);
                            continue;
                        }

                        tiles.push(Some(local_u16));
                        hits += 1;
                    }
                }

                if hits == 0 {
                    // No cells from this layer landed in this tileset.
                    // Skip emission entirely.
                    continue;
                }

                // Subasset key: first tileset keeps the legacy
                // `tiledata/{layer_id}` key for backward compatibility;
                // additional tilesets get `tiledata/{layer_id}/{first_gid}`.
                let subasset_key = if is_first_tileset {
                    format!("tiledata/{}", tile_layer.id)
                } else {
                    format!("tiledata/{}/{}", tile_layer.id, ts.first_gid)
                };
                let tile_data_id = ctx.subasset_id(&subasset_key);

                let tile_data = TileData::from_tiles(tiles);
                let bytes = tile_data.to_bytes().map_err(|err| {
                    AssetRegistryError::Import(format!("TileData encode error: {err}"))
                })?;

                let bin_path = cache_parent.join(format!("{tile_data_id}.bin"));
                fs::write(&bin_path, &bytes)?;
                let bin_hash = hash_bytes(&bytes);

                all_outputs.push(ImportOutput {
                    asset_id: tile_data_id,
                    subasset: Some(subasset_key),
                    type_name: "TileData".to_string(),
                    output_path: bin_path.to_string_lossy().to_string(),
                    output_hash: bin_hash,
                    dependencies: Vec::new(),
                });

                // Node naming: first tileset keeps the raw layer name so
                // existing scenes that look up children by name still
                // work. Additional tilesets get a deterministic
                // `_ts{first_gid}` suffix that is stable across runs and
                // sorts alphabetically (so directory listings stay
                // predictable).
                let (node_name, node_fragment) = if is_first_tileset {
                    (tile_layer.name.clone(), format!("tile_layer/{layer_idx}"))
                } else {
                    (
                        format!("{}_ts{}", tile_layer.name, ts.first_gid),
                        format!("tile_layer/{layer_idx}/ts{}", ts.first_gid),
                    )
                };

                tile_layer_node_infos.push(TileLayerNodeInfo {
                    node_name,
                    node_fragment,
                    layer_width: tile_layer.width,
                    layer_height: tile_layer.height,
                    offset_x: tile_layer.offset_x,
                    offset_y: tile_layer.offset_y,
                    tile_data_id,
                    tileset_id: ts.tileset_id,
                    sort_order: layer_sort_idx,
                    projection,
                });
                layer_sort_idx = layer_sort_idx.saturating_add(1);
                emitted_for_layer += 1;
            }

            if emitted_for_layer == 0 {
                // The layer had GIDs but none of them resolved against
                // any tileset. Surface that to help diagnose bad GID ranges.
                let any_non_empty = tile_layer.data.iter().any(|&g| g != 0);
                if any_non_empty {
                    tracing::warn!(
                        "Layer '{}': no GIDs resolved against any tileset; no tile data \
                         was emitted. Check the map's firstgid and tilecount ranges.",
                        tile_layer.name
                    );
                }
            }
        }
        // Object layers do not influence sort_order; the existing
        // single-tileset behavior incremented for every layer (including
        // object layers), but downstream callers only read sort_order
        // from emitted Tilemap children, so an object layer contributing
        // no sort step is observationally equivalent.
    }

    Ok(tile_layer_node_infos)
}

pub(super) fn projection_for_orientation(
    orientation: Orientation,
) -> Result<Projection, AssetRegistryError> {
    match orientation {
        Orientation::Orthogonal => Ok(Projection::Orthogonal),
        Orientation::Isometric => Ok(Projection::Isometric),
        Orientation::Staggered => Err(AssetRegistryError::Import(
            "staggered Tiled maps are not supported".to_string(),
        )),
        Orientation::Hexagonal => Err(AssetRegistryError::Import(
            "hexagonal Tiled maps are not supported".to_string(),
        )),
    }
}

fn source_row_for_output(orientation: Orientation, height: usize, output_row: usize) -> usize {
    match orientation {
        Orientation::Orthogonal => height - 1 - output_row,
        Orientation::Isometric | Orientation::Staggered | Orientation::Hexagonal => output_row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_matches_supported_tiled_orientations() {
        assert_eq!(
            projection_for_orientation(Orientation::Orthogonal).unwrap(),
            Projection::Orthogonal
        );
        assert_eq!(
            projection_for_orientation(Orientation::Isometric).unwrap(),
            Projection::Isometric
        );
    }

    #[test]
    fn unsupported_tiled_orientations_fail() {
        assert!(projection_for_orientation(Orientation::Staggered).is_err());
        assert!(projection_for_orientation(Orientation::Hexagonal).is_err());
    }

    #[test]
    fn orthogonal_rows_reverse_but_isometric_rows_do_not() {
        let orthogonal: Vec<usize> = (0..3)
            .map(|row| source_row_for_output(Orientation::Orthogonal, 3, row))
            .collect();
        let isometric: Vec<usize> = (0..3)
            .map(|row| source_row_for_output(Orientation::Isometric, 3, row))
            .collect();

        assert_eq!(orthogonal, vec![2, 1, 0]);
        assert_eq!(isometric, vec![0, 1, 2]);
    }
}

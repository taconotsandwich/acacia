use std::fs;
use std::path::Path;

use acacia_asset::{hash_bytes, AssetRegistryError, ImportContext, ImportOutput};
use acacia_core::AssetId;
use acacia_tilemap::tile_data::TileData;

use crate::tiled_map::{Layer, TiledMap};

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
}

pub(super) fn emit_tile_layer_data(
    ctx: &ImportContext,
    cache_parent: &Path,
    map: &TiledMap,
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
                // External / unresolved tilesets contribute no real data.
                if ts.tile_count == 0 {
                    continue;
                }

                let is_first_tileset = ts_idx == 0;
                let mut tiles: Vec<Option<u16>> = Vec::with_capacity(cell_count);
                let mut hits = 0usize;

                // Tiled tile data is row-major with the top row first
                // (Tiled is +Y down). The engine's tilemap renderer is
                // Y-up — cell row index grows +Y — so reverse the row
                // order on import to keep maps upright. Entity sprite
                // placement and the collision grid are authored in this
                // same Y-up space, so this keeps tiles, sprites, and
                // collision aligned.
                let layer_w = tile_layer.width as usize;
                let layer_h = tile_layer.height as usize;
                let row_reversed = (0..layer_h).rev().flat_map(|row| {
                    let base = row * layer_w;
                    tile_layer.data[base..base + layer_w].iter().copied()
                });
                for raw_gid in row_reversed {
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
                });
                layer_sort_idx = layer_sort_idx.saturating_add(1);
                emitted_for_layer += 1;
            }

            if emitted_for_layer == 0 {
                // The layer had GIDs but none of them resolved against
                // any tileset (e.g. all-external map). Surface that to
                // help diagnose missing tileset configuration.
                let any_non_empty = tile_layer.data.iter().any(|&g| g != 0);
                if any_non_empty {
                    tracing::warn!(
                        "Layer '{}': no GIDs resolved against any tileset; no tile data \
                         was emitted. This usually means the map references external \
                         tilesets that are not yet fully supported.",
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

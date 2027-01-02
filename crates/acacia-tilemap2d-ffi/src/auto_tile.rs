//! FFI exports for `Tilemap2D` auto-tiling: the deterministic seed plus single
//! and batch paint/erase operations. Every auto-tile operation validates up
//! front, writes a typed [`AutoTileFfiError`] byte into `out_error` (0 before
//! anything else can fail), overlays solved tiles during deferred dispatch,
//! and queues a single live-world command on flush.

use acacia_core::engine::{ToScript, glam_slice};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::sync::Arc;

use acacia_core::{Entity, Vector2Int};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::engine::tilemap2d::{
    apply_tilemap_2d_auto_tile_seed, check_tilemap_2d_auto_tile_seed, grid_kind_for_projection, solve_auto_tiles_2d,
};
use acacia_tilemap::{Tilemap2D, Tileset2D};
use acacia_tilemap_core::AutoTileError;
use acacia_tilemap_core::engine::{AutoTileFfiError, GridKind, Stagger};

use crate::common::{observed_tile, read_tilemap, update_tilemap};
use crate::layout::observed_layout;
use crate::overlays::{
    TilemapLayout, overlay_get_tilemap_auto_tile_seed, overlay_record_tilemap_auto_tile_seed,
    overlay_record_tilemap_tile,
};

fn observed_seed(e: Entity, tilemap: &Tilemap2D) -> u64 {
    is_deferred()
        .then(|| overlay_get_tilemap_auto_tile_seed(e))
        .flatten()
        .unwrap_or_else(|| tilemap.auto_tile_seed())
}

fn layout_grid_kind(layout: TilemapLayout) -> GridKind {
    grid_kind_for_projection(
        layout.projection,
        Stagger {
            axis: layout.stagger_axis,
            index: layout.stagger_index,
        },
    )
}

fn loaded_auto_tile_tileset(
    world: &World,
    tilemap: &Tilemap2D,
) -> Result<Arc<Tileset2D>, (StatusCode, AutoTileFfiError)> {
    let server = world.get_resource::<AssetServer>();
    match AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle()).get() {
        Some(tileset) => Ok(tileset),
        None => {
            set_last_error("tileset asset is not loaded");
            Err((StatusCode::NotReady, AutoTileFfiError::TilesetNotLoaded))
        }
    }
}

fn map_auto_tile_error(error: &AutoTileError) -> (StatusCode, AutoTileFfiError) {
    set_last_error(&error.to_string());
    let code = AutoTileFfiError::from_auto_tile_error(error);
    let status = match code {
        AutoTileFfiError::BoundsAllocation => StatusCode::InternalError,
        AutoTileFfiError::TilesetNotLoaded => StatusCode::NotReady,
        AutoTileFfiError::None
        | AutoTileFfiError::SetOutOfRange
        | AutoTileFfiError::TerrainOutOfRange
        | AutoTileFfiError::NoTile
        | AutoTileFfiError::BoundsOverflow => StatusCode::InvalidArgument,
    };
    (status, code)
}

fn run_auto_tiles(
    entity: FfiEntity,
    cells: Vec<Vector2Int>,
    set: u32,
    terrain: Option<u32>,
    out_error: Out<'_, u8>,
) -> StatusCode {
    let e = Entity::from(entity);
    if is_deferred() {
        let solved = with_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return Err((StatusCode::EntityDead, AutoTileFfiError::None));
            }
            let Some(tilemap) = world.get_component::<Tilemap2D>(e) else {
                set_last_error("entity has no Tilemap2D");
                return Err((StatusCode::ComponentNotFound, AutoTileFfiError::None));
            };
            let tileset = loaded_auto_tile_tileset(world, &tilemap)?;
            let seed = observed_seed(e, &tilemap);
            let grid_kind = layout_grid_kind(observed_layout(e, &tilemap));
            let writes = solve_auto_tiles_2d(grid_kind, &tileset, seed, set, terrain, glam_slice(&cells), |c| {
                observed_tile(e, &tilemap, c.to_script())
            })
            .map_err(|err| map_auto_tile_error(&err))?;
            if terrain.is_some() {
                let mut grown = tilemap.cell_bounds();
                for &cell in &cells {
                    grown = grown
                        .encapsulate(cell)
                        .ok_or_else(|| map_auto_tile_error(&AutoTileError::BoundsOverflow))?;
                }
            }
            Ok(writes)
        });
        let writes = match solved {
            Some(Ok(writes)) => writes,
            Some(Err((status, code))) => {
                out_error.write(code as u8);
                return status;
            }
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        };
        for &(cell, tile) in &writes {
            overlay_record_tilemap_tile(e, cell.x, cell.y, tile);
        }
        push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            let tileset = {
                let Some(tilemap) = world.get_component::<Tilemap2D>(e) else {
                    return;
                };
                let server = world.get_resource::<AssetServer>();
                AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle()).get()
            };
            let Some(tileset) = tileset else {
                return;
            };
            if let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e) {
                let _ = match terrain {
                    Some(t) => tilemap.set_auto_tiles(&cells, set, t, &tileset),
                    None => tilemap.erase_auto_tiles(&cells, set, &tileset),
                };
            }
        });
        return StatusCode::Ok;
    }

    let result = with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err((StatusCode::EntityDead, AutoTileFfiError::None));
        }
        let tileset = {
            let Some(tilemap) = world.get_component::<Tilemap2D>(e) else {
                set_last_error("entity has no Tilemap2D");
                return Err((StatusCode::ComponentNotFound, AutoTileFfiError::None));
            };
            loaded_auto_tile_tileset(world, &tilemap)?
        };
        let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e) else {
            set_last_error("entity has no Tilemap2D");
            return Err((StatusCode::ComponentNotFound, AutoTileFfiError::None));
        };
        let outcome = match terrain {
            Some(t) => tilemap.set_auto_tiles(&cells, set, t, &tileset),
            None => tilemap.erase_auto_tiles(&cells, set, &tileset),
        };
        outcome.map_err(|err| map_auto_tile_error(&err))
    });
    match result {
        Some(Ok(())) => StatusCode::Ok,
        Some(Err((status, code))) => {
            out_error.write(code as u8);
            status
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the deterministic seed used by 2D auto-tile operations. During
/// deferred dispatch the calling script's own pending write is visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_auto_tile_seed(entity: FfiEntity, out_seed: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_seed.is_null() {
            return report("out_seed", ArgError::Null { len: None });
        }
        match read_tilemap(entity, observed_seed) {
            Ok(seed) => {
                out_seed.write(seed);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the deterministic seed used by 2D auto-tile operations. Defers during
/// script dispatch with read-through via `acacia_tilemap2d_get_auto_tile_seed`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_auto_tile_seed(entity: FfiEntity, seed: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let seed = match read_tilemap(entity, |_, tilemap| check_tilemap_2d_auto_tile_seed(tilemap, seed)) {
            Ok(Ok(seed)) => seed,
            Ok(Err(never)) => match never {},
            Err(status) => return status,
        };
        update_tilemap(
            entity,
            |e| overlay_record_tilemap_auto_tile_seed(e, seed),
            move |tilemap| apply_tilemap_2d_auto_tile_seed(tilemap, seed),
        )
    })
}

/// Paint one cell with `terrain` from auto-tile `set`, updating the cell and
/// its neighbors in `set`. Writes an [`AutoTileFfiError`] code into `out_error`
/// (`0` before anything else can fail).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_auto_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    set: u32,
    terrain: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        run_auto_tiles(entity, vec![Vector2Int::new(x, y)], set, Some(terrain), out_error)
    })
}

/// Paint `count` packed `(x, y)` cells with `terrain` from auto-tile `set`,
/// solving all painted cells and affected neighbors from one snapshot. Writes
/// an [`AutoTileFfiError`] code into `out_error` (`0` before anything else can
/// fail).
///
/// # Safety
///
/// `cells` must point to `count * 2` readable `i32`s; it may be null only when
/// `count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_set_auto_tiles(
    entity: FfiEntity,
    cells: *const i32,
    count: i32,
    set: u32,
    terrain: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        // SAFETY: caller passes `cells` as `count` readable `(x, y)` pairs of `i32`,
        // or null with a zero count.
        let coords = match unsafe { slice(cells.cast::<[i32; 2]>(), count) } {
            Ok(coords) => coords,
            Err(err) => return report("cells", err),
        };
        let cells = coords.iter().copied().map(Vector2Int::from_array).collect();
        run_auto_tiles(entity, cells, set, Some(terrain), out_error)
    })
}

/// Erase one cell belonging to auto-tile `set` and re-solve its remaining
/// neighbors in `set`. Cells empty or outside `set` are left untouched. Writes
/// an [`AutoTileFfiError`] code into `out_error` (`0` before anything else can
/// fail).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_erase_auto_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    set: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        run_auto_tiles(entity, vec![Vector2Int::new(x, y)], set, None, out_error)
    })
}

/// Erase `count` packed `(x, y)` cells belonging to auto-tile `set` and
/// re-solve their remaining neighbors in `set`. Cells empty or outside `set`
/// are left untouched. Writes an [`AutoTileFfiError`] code into `out_error`
/// (`0` before anything else can fail).
///
/// # Safety
///
/// `cells` must point to `count * 2` readable `i32`s; it may be null only when
/// `count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_erase_auto_tiles(
    entity: FfiEntity,
    cells: *const i32,
    count: i32,
    set: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        // SAFETY: caller passes `cells` as `count` readable `(x, y)` pairs of `i32`,
        // or null with a zero count.
        let coords = match unsafe { slice(cells.cast::<[i32; 2]>(), count) } {
            Ok(coords) => coords,
            Err(err) => return report("cells", err),
        };
        let cells = coords.iter().copied().map(Vector2Int::from_array).collect();
        run_auto_tiles(entity, cells, set, None, out_error)
    })
}

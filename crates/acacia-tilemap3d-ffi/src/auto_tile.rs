//! FFI exports for `Tilemap3D` single and batch auto-tile paint and erase.
//! Every export writes `0` into `out_error` before anything else can fail,
//! validates up front, overlays solved tiles during deferred dispatch, and
//! queues one live-world command on flush.

use acacia_core::engine::{ToScript, glam_slice};
use acacia_tilemap3d::engine::Tilemap3DHandles;
use std::sync::Arc;

use acacia_core::{Entity, Vector3Int};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap_core::AutoTileError;
use acacia_tilemap_core::engine::AutoTileFfiError;
use acacia_tilemap3d::engine::solve_auto_tiles_3d;
use acacia_tilemap3d::{Tilemap3D, Tileset3D, loaded_tileset as loaded};

use crate::common::observed_tile;
use crate::pending::record_tile;
use crate::settings::observed_auto_tile_settings;

fn loaded_auto_tile_tileset(
    world: &World,
    tilemap: &Tilemap3D,
) -> Result<Arc<Tileset3D>, (StatusCode, AutoTileFfiError)> {
    let server = world.get_resource::<AssetServer>();
    loaded(server.as_deref(), tilemap.tileset_handle()).ok_or_else(|| {
        set_last_error("tileset asset is not loaded");
        (StatusCode::NotReady, AutoTileFfiError::TilesetNotLoaded)
    })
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
    cells: Vec<Vector3Int>,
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
            let Some(tilemap) = world.get_component::<Tilemap3D>(e) else {
                set_last_error("entity has no Tilemap3D");
                return Err((StatusCode::ComponentNotFound, AutoTileFfiError::None));
            };
            let tileset = loaded_auto_tile_tileset(world, &tilemap)?;
            let (layout, stagger, seed) = observed_auto_tile_settings(e, &tilemap);
            let writes = solve_auto_tiles_3d(layout, stagger, &tileset, seed, set, terrain, glam_slice(&cells), |c| {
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
            record_tile(e, cell.to_script(), tile);
        }
        push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            let tileset = {
                let Some(tilemap) = world.get_component::<Tilemap3D>(e) else {
                    return;
                };
                let server = world.get_resource::<AssetServer>();
                loaded(server.as_deref(), tilemap.tileset_handle())
            };
            let Some(tileset) = tileset else {
                return;
            };
            if let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(e) {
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
            let Some(tilemap) = world.get_component::<Tilemap3D>(e) else {
                set_last_error("entity has no Tilemap3D");
                return Err((StatusCode::ComponentNotFound, AutoTileFfiError::None));
            };
            loaded_auto_tile_tileset(world, &tilemap)?
        };
        let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(e) else {
            set_last_error("entity has no Tilemap3D");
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

/// Paint one 3D cell with `terrain` from auto-tile `set`, updating the cell
/// and its horizontal plus vertical neighbors in `set`. Writes an
/// [`AutoTileFfiError`] code into `out_error` (`0` before anything else can
/// fail).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_auto_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    set: u32,
    terrain: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        run_auto_tiles(entity, vec![Vector3Int::new(x, y, z)], set, Some(terrain), out_error)
    })
}

/// Paint `count` packed `(x, y, z)` cells with `terrain` from auto-tile `set`,
/// solving all painted cells and affected neighbors from one snapshot. Writes
/// an [`AutoTileFfiError`] code into `out_error` (`0` before anything else can
/// fail).
///
/// # Safety
///
/// `cells` must point to `count * 3` readable `i32`s; it may be null only when
/// `count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_set_auto_tiles(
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
        // SAFETY: caller passes `cells` as `count` readable `(x, y, z)` triples of `i32`,
        // or null with a zero count.
        let coords = match unsafe { slice(cells.cast::<[i32; 3]>(), count) } {
            Ok(coords) => coords,
            Err(err) => return report("cells", err),
        };
        let cells = coords.iter().copied().map(Vector3Int::from_array).collect();
        run_auto_tiles(entity, cells, set, Some(terrain), out_error)
    })
}

/// Erase one 3D cell belonging to auto-tile `set` and re-solve its remaining
/// neighbors in `set`. Cells empty or outside `set` are left untouched. Writes
/// an [`AutoTileFfiError`] code into `out_error` (`0` before anything else can
/// fail).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_erase_auto_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    set: u32,
    mut out_error: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_error.is_null() {
            return report("out_error", ArgError::Null { len: None });
        }
        out_error.reborrow().write(AutoTileFfiError::None as u8);
        run_auto_tiles(entity, vec![Vector3Int::new(x, y, z)], set, None, out_error)
    })
}

/// Erase `count` packed `(x, y, z)` cells belonging to auto-tile `set` and
/// re-solve their remaining neighbors in `set`. Cells empty or outside `set`
/// are left untouched. Writes an [`AutoTileFfiError`] code into `out_error`
/// (`0` before anything else can fail).
///
/// # Safety
///
/// `cells` must point to `count * 3` readable `i32`s; it may be null only when
/// `count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_erase_auto_tiles(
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
        // SAFETY: caller passes `cells` as `count` readable `(x, y, z)` triples of `i32`,
        // or null with a zero count.
        let coords = match unsafe { slice(cells.cast::<[i32; 3]>(), count) } {
            Ok(coords) => coords,
            Err(err) => return report("cells", err),
        };
        let cells = coords.iter().copied().map(Vector3Int::from_array).collect();
        run_auto_tiles(entity, cells, set, None, out_error)
    })
}

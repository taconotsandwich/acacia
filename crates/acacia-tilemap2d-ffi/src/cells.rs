use crate::overlays::overlay_record_tilemap_tile;
use acacia_core::engine::ToScript;
use acacia_core::{RectInt, Vector2Int};
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::{Tilemap2D, TilemapBoundsError2D};
use glam::IVec2;

use crate::common::{
    BoundsOut, TileOut, bounds_error_status, cell_from, checked_tile_id, loaded_tileset, observed_tile, with_tilemap,
    with_world,
};

/// Read the cell bounds of an entity's `Tilemap2D`: the min cell and the
/// size. During deferred dispatch this reads the committed bounds; growth
/// from the calling script's pending writes lands when they flush.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_cell_bounds(
    entity: FfiEntity,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match BoundsOut::new(out_x, out_y, out_width, out_height) {
            Ok(out) => out,
            Err(status) => return status,
        };
        with_tilemap(entity, |_, _, tilemap| out.write(tilemap.cell_bounds()))
    })
}

/// Resize the cell bounds to `(x, y, width, height)`, keeping the tiles
/// inside both the old and the new bounds and dropping the rest. The resize
/// defers like `acacia_tilemap2d_set_tile` during script dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_resize_bounds(
    entity: FfiEntity,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(bounds) = RectInt::try_new(Vector2Int::new(x, y), Vector2Int::new(width, height)) else {
            set_last_error(&format!("bounds ({x}, {y}, {width}, {height}) are not representable"));
            return StatusCode::InvalidArgument;
        };
        edit_bounds(entity, move |tilemap| tilemap.resize_bounds(bounds))
    })
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does. The compress defers like
/// `acacia_tilemap2d_set_tile` during script dispatch and then sees the
/// script's earlier writes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_compress_bounds(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| edit_bounds(entity, Tilemap2D::compress_bounds))
}

/// Apply a bounds edit to the entity's `Tilemap2D` now, or queue it during
/// deferred dispatch; a queued edit that fails at the flush is dropped.
fn edit_bounds<F>(entity: FfiEntity, edit: F) -> StatusCode
where
    F: FnOnce(&mut Tilemap2D) -> Result<(), TilemapBoundsError2D> + Send + Sync + 'static,
{
    let status = with_tilemap(entity, |_, _, _| StatusCode::Ok);
    if status != StatusCode::Ok {
        return status;
    }

    let e = acacia_core::Entity::from(entity);
    if is_deferred() {
        push_world_command(move |world| {
            if world.is_alive(e)
                && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e)
            {
                let _ = edit(&mut tilemap);
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e) else {
            set_last_error("entity has no Tilemap2D");
            return StatusCode::ComponentNotFound;
        };
        match edit(&mut tilemap) {
            Ok(()) => StatusCode::Ok,
            Err(err) => bounds_error_status(err),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the cell value: the tile id (`-1` = empty, which every cell outside
/// the bounds is), its flip bits (horizontal 1, vertical 2, diagonal 4) and
/// its tint palette index (both `0` for an empty cell). During deferred
/// dispatch the calling script's own pending writes are visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_tile: Out<'_, i32>,
    out_flips: Out<'_, u8>,
    out_tint: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match TileOut::new(out_tile, out_flips, out_tint) {
            Ok(out) => out,
            Err(status) => return status,
        };
        with_tilemap(entity, |_, e, tilemap| {
            out.write(observed_tile(e, tilemap, IVec2::new(x, y)))
        })
    })
}

/// Read the live scene-tile root entity spawned at cell `(x, y)`.
/// `out_found = 0` when the cell has no live spawned instance. During
/// deferred dispatch this reads the committed spawned instances.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_instance_at(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_instance: Out<'_, FfiEntity>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_instance.is_null() {
            return report("out_instance", ArgError::Null { len: None });
        }
        if out_found.is_null() {
            return report("out_found", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, _, tilemap| {
            let instance = tilemap
                .instance_at(IVec2::new(x, y))
                .filter(|&instance| world.is_alive(instance));
            out_instance.write(instance.map_or(FfiEntity(0), FfiEntity::from));
            out_found.write(u8::from(instance.is_some()));
            StatusCode::Ok
        })
    })
}

/// Write the tile id at a cell (`-1` clears) with its flip bits (horizontal
/// 1, vertical 2, diagonal 4) and its tint palette index (a clear takes `0`
/// for both). A tile outside the bounds grows them to hold the cell. Real ids
/// are validated against the loaded tileset; the write defers like every
/// other component setter during script dispatch, with read-through via
/// `acacia_tilemap2d_get_tile`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    tile_id: i32,
    flips: u8,
    tint: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // Validate against a read-only view first so the deferred path rejects
        // bad writes at call time instead of dropping them at flush time.
        let validated = with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return Err(StatusCode::EntityDead);
            }
            let Some(tilemap) = world.get_component::<Tilemap2D>(e) else {
                set_last_error("entity has no Tilemap2D");
                return Err(StatusCode::ComponentNotFound);
            };
            let cell = IVec2::new(x, y);
            let tile = cell_from(tile_id, flips, tint, |id| {
                checked_tile_id(&*loaded_tileset(world, &tilemap)?, id)
            })?;
            // Growth that overflows is refused now; a deferred write that fails
            // at flush (bounds moved meanwhile, or no memory) is dropped.
            let bounds = tilemap.cell_bounds();
            if !tile.is_empty() && bounds.encapsulate(cell.to_script()).is_none() {
                return Err(bounds_error_status(TilemapBoundsError2D::Overflow { bounds, cell }));
            }
            Ok((cell, tile))
        });
        let (cell, tile) = match validated {
            Some(Ok(write)) => write,
            Some(Err(status)) => return status,
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        };

        if is_deferred() {
            let e = acacia_core::Entity::from(entity);
            overlay_record_tilemap_tile(e, cell.x, cell.y, tile);
            push_world_command(move |world| {
                if world.is_alive(e)
                    && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e)
                {
                    let _ = tilemap.set_tile(cell, tile);
                }
            });
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e) else {
                set_last_error("entity has no Tilemap2D");
                return StatusCode::ComponentNotFound;
            };
            match tilemap.set_tile(cell, tile) {
                Ok(()) => StatusCode::Ok,
                Err(err) => bounds_error_status(err),
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Whether the cell holds a tile whose tileset definition carries a collision
/// shape. Sees the calling script's pending writes during deferred dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_cell_has_collision(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_has_collision: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_collision.is_null() {
            return report("out_has_collision", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let tileset = match loaded_tileset(world, tilemap) {
                Ok(tileset) => tileset,
                Err(status) => return status,
            };
            let has = observed_tile(e, tilemap, IVec2::new(x, y))
                .tile_id()
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|id| acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset).get(id))
                .is_some_and(|def| def.collision.is_some());
            out_has_collision.write(u8::from(has));
            StatusCode::Ok
        })
    })
}

/// Whether a tileset tile definition carries a collision shape.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_collision.is_null() {
            return report("out_has_collision", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, _, tilemap| {
            let tileset = match loaded_tileset(world, tilemap) {
                Ok(tileset) => tileset,
                Err(status) => return status,
            };
            let id = match checked_tile_id(&tileset, tile_id) {
                Ok(id) => id,
                Err(status) => return status,
            };
            let has = acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[id as usize]
                .collision
                .is_some();
            out_has_collision.write(u8::from(has));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_cell_has_navigation(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_has_navigation: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_navigation.is_null() {
            return report("out_has_navigation", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let tileset = match loaded_tileset(world, tilemap) {
                Ok(tileset) => tileset,
                Err(status) => return status,
            };
            let cell = IVec2::new(x, y);
            let has = if is_deferred() {
                observed_tile(e, tilemap, cell)
                    .tile_id()
                    .is_some_and(|id| tilemap.tile_has_navigation(id, &tileset))
            } else {
                tilemap.cell_has_navigation(cell, &tileset)
            };
            out_has_navigation.write(u8::from(has));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_has_navigation(
    entity: FfiEntity,
    tile_id: i32,
    out_has_navigation: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_navigation.is_null() {
            return report("out_has_navigation", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, _, tilemap| {
            let tileset = match loaded_tileset(world, tilemap) {
                Ok(tileset) => tileset,
                Err(status) => return status,
            };
            let id = match checked_tile_id(&tileset, tile_id) {
                Ok(id) => id,
                Err(status) => return status,
            };
            out_has_navigation.write(u8::from(tilemap.tile_has_navigation(id, &tileset)));
            StatusCode::Ok
        })
    })
}

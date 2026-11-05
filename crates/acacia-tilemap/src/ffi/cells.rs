use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_record_tilemap_tile, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::IVec2;

use crate::{Projection, RectInt, TileCell, Tilemap2D, TilemapBoundsError};

use super::common::{
    bounds_error_status, checked_tile_id, loaded_tileset, observed_tile, with_tilemap, with_world,
};

/// Read the cell bounds of an entity's `Tilemap2D`: the min cell and the
/// size. During deferred dispatch this reads the committed bounds; growth
/// from the calling script's pending writes lands when they flush.
///
/// # Safety
///
/// `out_x`, `out_y`, `out_width` and `out_height` must be valid, writable
/// `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_get_cell_bounds(
    entity: FfiEntity,
    out_x: *mut i32,
    out_y: *mut i32,
    out_width: *mut i32,
    out_height: *mut i32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() || out_width.is_null() || out_height.is_null() {
        set_last_error("null bounds output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        let bounds = tilemap.cell_bounds();
        unsafe {
            *out_x = bounds.position().x;
            *out_y = bounds.position().y;
            *out_width = bounds.size().x;
            *out_height = bounds.size().y;
        }
        StatusCode::Ok
    })
}

/// Resize the cell bounds to `(x, y, width, height)`, keeping the tiles
/// inside both the old and the new bounds and dropping the rest. The resize
/// defers like `acacia_tilemap_set_tile` during script dispatch.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_resize_bounds(
    entity: FfiEntity,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> StatusCode {
    let Some(bounds) = RectInt::try_new(IVec2::new(x, y), IVec2::new(width, height)) else {
        set_last_error(&format!(
            "bounds ({x}, {y}, {width}, {height}) are not representable"
        ));
        return StatusCode::InvalidArgument;
    };
    edit_bounds(entity, move |tilemap| tilemap.resize_bounds(bounds))
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does. The compress defers like
/// `acacia_tilemap_set_tile` during script dispatch and then sees the
/// script's earlier writes.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_compress_bounds(entity: FfiEntity) -> StatusCode {
    edit_bounds(entity, Tilemap2D::compress_bounds)
}

/// Apply a bounds edit to the entity's `Tilemap2D` now, or queue it during
/// deferred dispatch; a queued edit that fails at the flush is dropped.
fn edit_bounds<F>(entity: FfiEntity, edit: F) -> StatusCode
where
    F: FnOnce(&mut Tilemap2D) -> Result<(), TilemapBoundsError> + Send + Sync + 'static,
{
    let status = with_tilemap(entity, |_, _, _| StatusCode::Ok);
    if status != StatusCode::Ok {
        return status;
    }

    let e = acacia_core::Entity::from(entity);
    if is_deferred() {
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(tilemap) = world.get_component_mut::<Tilemap2D>(e) {
                    let _ = edit(tilemap);
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let Some(tilemap) = world.get_component_mut::<Tilemap2D>(e) else {
            set_last_error("entity has no Tilemap2D");
            return StatusCode::ComponentNotFound;
        };
        match edit(tilemap) {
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

/// Read the `Tilemap2D` projection: 0 = Orthogonal, 1 = Isometric.
///
/// # Safety
///
/// `out_projection` must be a valid, writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_get_projection(
    entity: FfiEntity,
    out_projection: *mut u8,
) -> StatusCode {
    if out_projection.is_null() {
        set_last_error("null projection output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        unsafe {
            *out_projection = match tilemap.projection() {
                Projection::Orthogonal => 0,
                Projection::Isometric => 1,
            };
        }
        StatusCode::Ok
    })
}

/// Read the tile id at a cell (`-1` = empty, which every cell outside the
/// bounds is). During deferred dispatch the calling script's own pending
/// `set_tile` writes are visible.
///
/// # Safety
///
/// `out_tile` must be a valid, writable `i32` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_get_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_tile: *mut i32,
) -> StatusCode {
    if out_tile.is_null() {
        set_last_error("null tile output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, e, tilemap| {
        let tile = observed_tile(e, tilemap, IVec2::new(x, y));
        unsafe {
            *out_tile = tile
                .tile_id()
                .and_then(|id| i32::try_from(id).ok())
                .unwrap_or(-1)
        };
        StatusCode::Ok
    })
}

/// Write the tile id at a cell (`-1` clears). A tile outside the bounds grows
/// them to hold the cell. Real ids are validated against the loaded tileset;
/// the write defers like every other component setter during script
/// dispatch, with read-through via `acacia_tilemap_get_tile`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_set_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    tile_id: i32,
) -> StatusCode {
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
        let tile = if tile_id == -1 {
            TileCell::EMPTY
        } else {
            let tileset = loaded_tileset(world, &tilemap)?;
            TileCell::new(checked_tile_id(&tileset, tile_id)?)
        };
        // Growth that overflows is refused now; a deferred write that fails
        // at flush (bounds moved meanwhile, or no memory) is dropped.
        let bounds = tilemap.cell_bounds();
        if !tile.is_empty() && bounds.encapsulate(cell).is_none() {
            return Err(bounds_error_status(TilemapBoundsError::Overflow {
                bounds,
                cell,
            }));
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
        overlay_record_tilemap_tile(e, cell.x, cell.y, tile.tile_id());
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(tilemap) = world.get_component_mut::<Tilemap2D>(e) {
                    let _ = tilemap.set_tile(cell, tile);
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let Some(tilemap) = world.get_component_mut::<Tilemap2D>(e) else {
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
}

/// Whether the cell holds a tile whose tileset definition carries a collision
/// shape. Sees the calling script's pending writes during deferred dispatch.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_cell_has_collision(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let has = observed_tile(e, tilemap, IVec2::new(x, y))
            .tile_id()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| tileset.tiles.get(id))
            .is_some_and(|def| def.collision.is_some());
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

/// Whether a tileset tile definition carries a collision shape.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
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
        let has = tileset.tiles[id as usize].collision.is_some();
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

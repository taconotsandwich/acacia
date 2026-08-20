use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_record_tilemap_tile, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::{Projection, TileCell, Tilemap2D};

use super::common::{
    checked_cell, checked_tile_id, loaded_tileset, observed_tile, with_tilemap, with_world,
};

/// Read the grid dimensions of an entity's `Tilemap2D` component.
///
/// # Safety
///
/// `out_width` and `out_height` must be valid, writable `u32` pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_get_size(
    entity: FfiEntity,
    out_width: *mut u32,
    out_height: *mut u32,
) -> StatusCode {
    if out_width.is_null() || out_height.is_null() {
        set_last_error("null size output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        unsafe {
            *out_width = tilemap.size().x;
            *out_height = tilemap.size().y;
        }
        StatusCode::Ok
    })
}

/// Read the `Tilemap2D` projection: 0 = Orthogonal, 1 = Isometric.
///
/// # Safety
///
/// `out_projection` must be a valid, writable `u8` pointer.
#[no_mangle]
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

/// Read the tile id at a cell (`-1` = empty). During deferred dispatch the
/// calling script's own pending `set_tile` writes are visible.
///
/// # Safety
///
/// `out_tile` must be a valid, writable `i32` pointer.
#[no_mangle]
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
        let (cx, cy) = match checked_cell(tilemap, x, y) {
            Ok(cell) => cell,
            Err(status) => return status,
        };
        let tile = observed_tile(e, tilemap, cx, cy);
        unsafe {
            *out_tile = tile
                .tile_id()
                .and_then(|id| i32::try_from(id).ok())
                .unwrap_or(-1)
        };
        StatusCode::Ok
    })
}

/// Write the tile id at a cell (`-1` clears). Real ids are validated against
/// the loaded tileset; the write defers like every other component setter
/// during script dispatch, with read-through via `acacia_tilemap_get_tile`.
#[no_mangle]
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
        let (cx, cy) = checked_cell(&tilemap, x, y)?;
        let tile = if tile_id == -1 {
            TileCell::EMPTY
        } else {
            let tileset = loaded_tileset(world, &tilemap)?;
            TileCell::new(checked_tile_id(&tileset, tile_id)?)
        };
        Ok((cx, cy, tile))
    });
    let (cx, cy, tile) = match validated {
        Some(Ok(write)) => write,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };

    if is_deferred() {
        let e = acacia_core::Entity::from(entity);
        overlay_record_tilemap_tile(e, cx, cy, tile.tile_id());
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(tilemap) = world.get_component_mut::<Tilemap2D>(e) {
                    let _ = tilemap.set_tile(cx, cy, tile);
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
        match tilemap.set_tile(cx, cy, tile) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err.to_string());
                StatusCode::InvalidArgument
            }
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
#[no_mangle]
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
        let (cx, cy) = match checked_cell(tilemap, x, y) {
            Ok(cell) => cell,
            Err(status) => return status,
        };
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let has = observed_tile(e, tilemap, cx, cy)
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
#[no_mangle]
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

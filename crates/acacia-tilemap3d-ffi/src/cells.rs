use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap3d::Tilemap3D;
use glam::IVec3;

use crate::common::{
    apply, bounds_out, bounds_status, check_growth, checked_bounds, observed_tile, tileset_cell, with_tilemap,
    write_cells, write_tile,
};
use crate::pending::{record_clear_all, record_fill, record_resize, record_tile};

/// Validate an edit against the committed tilemap, then apply it now or
/// queue it during deferred dispatch. `record` notes what a queued edit
/// leaves in the cells, so `acacia_tilemap3d_get_tile` reads it back
/// before the flush.
fn edit<V: Copy + Send + Sync + 'static>(
    entity: FfiEntity,
    validate: impl FnOnce(&World, &Tilemap3D) -> Result<V, StatusCode>,
    record: impl FnOnce(acacia_core::Entity, V),
    change: impl FnOnce(&mut Tilemap3D, V) -> StatusCode + Send + Sync + 'static,
) -> StatusCode {
    let mut validated = None;
    let status = with_tilemap(entity, |world, _, tilemap| match validate(world, tilemap) {
        Ok(value) => {
            validated = Some(value);
            StatusCode::Ok
        }
        Err(status) => status,
    });
    let Some(value) = validated else {
        return status;
    };
    let e = acacia_core::Entity::from(entity);
    if is_deferred() {
        record(e, value);
    }
    apply(e, move |tilemap| change(tilemap, value))
}

/// Read the cell bounds of an entity's `Tilemap3D` as the min cell and the
/// size, six `i32`s. During deferred dispatch this reads the committed
/// bounds; growth from the calling script's pending writes lands when they
/// flush.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_cell_bounds(entity: FfiEntity, out_bounds: Out<'_, [i32; 6]>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        with_tilemap(entity, |_, _, tilemap| {
            out_bounds.write(bounds_out(tilemap.cell_bounds()));
            StatusCode::Ok
        })
    })
}

/// Resize the cell bounds to the box at `(x, y, z)` of size `(width,
/// height, depth)`, keeping the tiles inside both the old and the new
/// bounds and dropping the rest. Defers during script dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_resize_bounds(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let bounds = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
            Ok(bounds) => bounds,
            Err(status) => return status,
        };
        edit(
            entity,
            |_, _| Ok(bounds),
            record_resize,
            |tilemap, bounds| {
                tilemap.resize_bounds(bounds);
                StatusCode::Ok
            },
        )
    })
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does. Defers during script dispatch and then
/// sees the script's earlier writes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_compress_bounds(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        edit(
            entity,
            |_, _| Ok(()),
            |_, ()| {},
            |tilemap, ()| {
                tilemap.compress_bounds();
                StatusCode::Ok
            },
        )
    })
}

/// Read the cell value at `(x, y, z)`: the tile id (`-1` = empty, which
/// every cell outside the bounds is) and the orientation index. During
/// deferred dispatch the calling script's own pending writes are visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_tile: Out<'_, i32>,
    out_orientation: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_tile.is_null() {
            return report("out_tile", ArgError::Null { len: None });
        }
        if out_orientation.is_null() {
            return report("out_orientation", ArgError::Null { len: None });
        }
        with_tilemap(entity, |_, e, tilemap| {
            let tile = observed_tile(e, tilemap, IVec3::new(x, y, z));
            write_tile(tile, out_tile, out_orientation);
            StatusCode::Ok
        })
    })
}

/// Read the live scene-tile root entity spawned at cell `(x, y, z)`.
/// `out_found = 0` when the cell has no live spawned instance. During
/// deferred dispatch this reads the committed spawned instances.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_instance_at(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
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
                .instance_at(IVec3::new(x, y, z))
                .filter(|&instance| world.is_alive(instance));
            out_instance.write(instance.map_or(FfiEntity(0), FfiEntity::from));
            out_found.write(u8::from(instance.is_some()));
            StatusCode::Ok
        })
    })
}

/// Write the tile id at `(x, y, z)` turned to orientation index
/// `orientation` (`tile_id = -1` clears). A tile outside the bounds grows
/// them to hold the cell. A real id is validated against the loaded
/// tileset; the write defers during script dispatch, with read-through via
/// `acacia_tilemap3d_get_tile`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cell = IVec3::new(x, y, z);
        edit(
            entity,
            |world, tilemap| {
                let tile = tileset_cell(world, tilemap, tile_id, orientation)?;
                if !tile.is_empty() {
                    check_growth(tilemap.cell_bounds(), cell, cell)?;
                }
                Ok(tile)
            },
            move |e, tile| record_tile(e, cell, tile),
            move |tilemap, tile| bounds_status(tilemap.set_tile(cell, tile)),
        )
    })
}

/// Write one tile id and orientation to every cell of the box at `(x, y,
/// z)` of size `(width, height, depth)`. A tile grows the bounds to hold
/// the box; `tile_id = -1` clears the box's cells inside the bounds.
/// Validated and deferred like `acacia_tilemap3d_set_tile`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_tilemap3d_box_fill(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let area = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
            Ok(area) => area,
            Err(status) => return status,
        };
        edit(
            entity,
            |world, tilemap| {
                let tile = tileset_cell(world, tilemap, tile_id, orientation)?;
                if !tile.is_empty() && !area.is_empty() {
                    check_growth(
                        tilemap.cell_bounds(),
                        area.min().to_glam(),
                        area.max().to_glam() - IVec3::ONE,
                    )?;
                }
                Ok(tile)
            },
            move |e, tile| record_fill(e, area, tile),
            move |tilemap, tile| bounds_status(tilemap.box_fill(area, tile)),
        )
    })
}

/// Empty every cell, keeping the bounds. Defers during script dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_clear_all_cells(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        edit(
            entity,
            |_, _| Ok(()),
            |e, ()| record_clear_all(e),
            |tilemap, ()| {
                tilemap.clear_all_cells();
                StatusCode::Ok
            },
        )
    })
}

/// Read how many cells hold a tile. During deferred dispatch this reads
/// the committed cells.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_used_cell_count(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        with_tilemap(entity, |_, _, tilemap| {
            let Ok(count) = i32::try_from(tilemap.used_cell_count()) else {
                set_last_error("the used cell count does not fit an i32");
                return StatusCode::InvalidArgument;
            };
            out_count.write(count);
            StatusCode::Ok
        })
    })
}

/// Read the cells that hold a tile, chunk by chunk, as `x, y, z` triples.
/// `out_count` always receives the cell count; the cells are copied into
/// `out_cells` only when `capacity` cells fit them all, so callers probe
/// with `capacity = 0` and retry. During deferred dispatch this reads the
/// committed cells.
///
/// # Safety
///
/// `out_cells` must point to `capacity * 3` writable `i32`s; it may be null
/// only when `capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_get_used_cells(
    entity: FfiEntity,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_cells` as `capacity` writable `x, y, z` triples
        // of `i32`, or null with a zero capacity.
        let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 3]>(), capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_cells", err),
        };
        with_tilemap(entity, |_, _, tilemap| {
            write_cells(tilemap.get_used_cells().map(|(cell, _)| cell), out_cells, out_count)
        })
    })
}

/// Read the cells that hold tile `tile_id`, like
/// `acacia_tilemap3d_get_used_cells`.
///
/// # Safety
///
/// The same contract as `acacia_tilemap3d_get_used_cells`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_get_used_cells_by_tile(
    entity: FfiEntity,
    tile_id: i32,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_cells` as `capacity` writable `x, y, z` triples
        // of `i32`, or null with a zero capacity.
        let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 3]>(), capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_cells", err),
        };
        let Ok(id) = u32::try_from(tile_id) else {
            set_last_error(&format!("tile id {tile_id} is not an index"));
            return StatusCode::InvalidArgument;
        };
        with_tilemap(entity, |_, _, tilemap| {
            write_cells(tilemap.get_used_cells_by_tile(id), out_cells, out_count)
        })
    })
}

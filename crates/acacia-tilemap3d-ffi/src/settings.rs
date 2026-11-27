//! The tilemap-wide settings: the cell size, the tile anchor and shadow
//! casting. A set defers during script dispatch, and the calling script
//! reads its own pending value back.

use acacia_core::Entity;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use acacia_tilemap::tilemap3d::{Tilemap3D, Tilemap3DSettingError};
use glam::Vec3;

use crate::common::{apply, ffi_vec3, with_tilemap};

const CELL_SIZE: &str = "acacia.tilemap3d.cell_size";
const TILE_ANCHOR: &str = "acacia.tilemap3d.tile_anchor";
const CAST_SHADOWS: &str = "acacia.tilemap3d.cast_shadows";

/// The calling script's pending value under `key` during deferred
/// dispatch, else `committed`.
fn observed<T: Clone + 'static>(e: Entity, key: &'static str, committed: T) -> T {
    if is_deferred()
        && let Some(pending) = overlay_get_value(e, key)
    {
        return pending;
    }
    committed
}

fn setting_status(result: Result<(), Tilemap3DSettingError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(err) => {
            set_last_error(&err.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// Set a setting now, or queue it and record it under `key` during
/// deferred dispatch. The caller validated `value`.
fn write<T: Copy + Send + Sync + 'static>(
    entity: FfiEntity,
    key: &'static str,
    value: T,
    set: fn(&mut Tilemap3D, T) -> Result<(), Tilemap3DSettingError>,
) -> StatusCode {
    let status = with_tilemap(entity, |_, _, _| StatusCode::Ok);
    if status != StatusCode::Ok {
        return status;
    }
    let e = Entity::from(entity);
    if is_deferred() {
        overlay_record_value(e, key, value);
    }
    apply(e, move |tilemap| setting_status(set(tilemap, value)))
}

/// Write the vector setting `read` returns, or the calling script's pending
/// value under `key`.
fn read_vec3(
    entity: FfiEntity,
    key: &'static str,
    read: fn(&Tilemap3D) -> Vec3,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    with_tilemap(entity, |_, e, tilemap| {
        out.write(ffi_vec3(observed(e, key, read(tilemap))));
        StatusCode::Ok
    })
}

/// Read the size of one cell in tilemap-local units.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_cell_size(
    entity: FfiEntity,
    out_cell_size: Out<'_, FfiVec3>,
) -> StatusCode {
    if out_cell_size.is_null() {
        return report("out_cell_size", ArgError::Null { len: None });
    }
    read_vec3(entity, CELL_SIZE, Tilemap3D::cell_size, out_cell_size)
}

/// Set the size of one cell; every component must be finite and above
/// zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_cell_size(
    entity: FfiEntity,
    cell_size: FfiVec3,
) -> StatusCode {
    let cell_size = Vec3::new(cell_size.x, cell_size.y, cell_size.z);
    if let Err(err) = Tilemap3DSettingError::check_cell_size(cell_size) {
        return setting_status(Err(err));
    }
    write(entity, CELL_SIZE, cell_size, Tilemap3D::set_cell_size)
}

/// Read where a tile sits in its cell, as a fraction of the cell size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_tile_anchor(
    entity: FfiEntity,
    out_tile_anchor: Out<'_, FfiVec3>,
) -> StatusCode {
    if out_tile_anchor.is_null() {
        return report("out_tile_anchor", ArgError::Null { len: None });
    }
    read_vec3(entity, TILE_ANCHOR, Tilemap3D::tile_anchor, out_tile_anchor)
}

/// Set where a tile sits in its cell; every component must be finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_tile_anchor(
    entity: FfiEntity,
    tile_anchor: FfiVec3,
) -> StatusCode {
    let tile_anchor = Vec3::new(tile_anchor.x, tile_anchor.y, tile_anchor.z);
    if let Err(err) = Tilemap3DSettingError::check_tile_anchor(tile_anchor) {
        return setting_status(Err(err));
    }
    write(entity, TILE_ANCHOR, tile_anchor, Tilemap3D::set_tile_anchor)
}

/// Read whether the tiles cast shadows: 1 or 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_cast_shadows(
    entity: FfiEntity,
    out_cast_shadows: Out<'_, u8>,
) -> StatusCode {
    if out_cast_shadows.is_null() {
        return report("out_cast_shadows", ArgError::Null { len: None });
    }
    with_tilemap(entity, |_, e, tilemap| {
        let cast = observed(e, CAST_SHADOWS, tilemap.cast_shadows());
        out_cast_shadows.write(u8::from(cast));
        StatusCode::Ok
    })
}

/// Set whether the tiles cast shadows: any non-zero value turns them on.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_cast_shadows(
    entity: FfiEntity,
    cast_shadows: u8,
) -> StatusCode {
    write(entity, CAST_SHADOWS, cast_shadows != 0, |tilemap, cast| {
        tilemap.set_cast_shadows(cast);
        Ok(())
    })
}

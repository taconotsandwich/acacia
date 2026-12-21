//! The tilemap-wide settings: the cell size, the tile anchor and shadow
//! casting. A set validates through `acacia_tilemap::engine::tilemap3d` and
//! routes through `checked_write` so deferred script callbacks read back
//! their own pending values.

use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use acacia_tilemap::engine::tilemap3d::{
    apply_tilemap_3d_casts_shadows, apply_tilemap_3d_cell_size, apply_tilemap_3d_tile_anchor,
    check_tilemap_3d_casts_shadows, check_tilemap_3d_cell_size, check_tilemap_3d_tile_anchor,
};
use acacia_tilemap::tilemap3d::Tilemap3D;
use glam::Vec3;

use crate::common::ffi_vec3;

const OVERLAY_KEY: &str = "acacia.tilemap3d.settings";
const MISSING: &str = "entity has no Tilemap3D";

/// Read the size of one cell in tilemap-local units.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_cell_size(entity: FfiEntity, out_cell_size: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_cell_size.is_null() {
            return report("out_cell_size", ArgError::Null { len: None });
        }
        match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
            Ok(tilemap) => {
                out_cell_size.write(ffi_vec3(tilemap.cell_size()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the size of one cell; every component must be finite and above
/// zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_cell_size(entity: FfiEntity, cell_size: FfiVec3) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cell_size = Vec3::new(cell_size.x, cell_size.y, cell_size.z);
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_cell_size(tilemap, cell_size),
            apply_tilemap_3d_cell_size,
        )
    })
}

/// Read where a tile sits in its cell, as a fraction of the cell size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_tile_anchor(entity: FfiEntity, out_tile_anchor: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_tile_anchor.is_null() {
            return report("out_tile_anchor", ArgError::Null { len: None });
        }
        match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
            Ok(tilemap) => {
                out_tile_anchor.write(ffi_vec3(tilemap.tile_anchor()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set where a tile sits in its cell; every component must be finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_tile_anchor(entity: FfiEntity, tile_anchor: FfiVec3) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let tile_anchor = Vec3::new(tile_anchor.x, tile_anchor.y, tile_anchor.z);
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_tile_anchor(tilemap, tile_anchor),
            apply_tilemap_3d_tile_anchor,
        )
    })
}

/// Read whether the tiles cast shadows: 1 or 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_casts_shadows(entity: FfiEntity, out_casts_shadows: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_casts_shadows.is_null() {
            return report("out_casts_shadows", ArgError::Null { len: None });
        }
        match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
            Ok(tilemap) => {
                out_casts_shadows.write(u8::from(tilemap.casts_shadows()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set whether the tiles cast shadows: any non-zero value turns them on.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_casts_shadows(entity: FfiEntity, casts_shadows: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_casts_shadows(tilemap, casts_shadows != 0),
            apply_tilemap_3d_casts_shadows,
        )
    })
}

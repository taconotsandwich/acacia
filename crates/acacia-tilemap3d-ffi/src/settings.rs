//! The tilemap-wide settings: the cell size, the tile anchor, shadow
//! casting, and the cell layout with its stagger and hex side length. A set
//! validates through `acacia_tilemap3d::engine` and routes through
//! `checked_write` so deferred script callbacks read back their own pending
//! values.

use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::{is_deferred, overlay_read_value};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use acacia_tilemap_core::engine::Stagger;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use acacia_tilemap3d::engine::{
    apply_tilemap_3d_auto_tile_seed, apply_tilemap_3d_cell_layout, apply_tilemap_3d_cell_size,
    apply_tilemap_3d_hex_side_length, apply_tilemap_3d_receive_shadows, apply_tilemap_3d_shadow_casting_mode,
    apply_tilemap_3d_stagger_axis, apply_tilemap_3d_stagger_index, apply_tilemap_3d_tile_anchor,
    check_tilemap_3d_auto_tile_seed, check_tilemap_3d_cell_layout, check_tilemap_3d_cell_size,
    check_tilemap_3d_hex_side_length, check_tilemap_3d_receive_shadows, check_tilemap_3d_shadow_casting_mode,
    check_tilemap_3d_stagger_axis, check_tilemap_3d_stagger_index, check_tilemap_3d_tile_anchor,
};
use acacia_tilemap3d::{Tilemap3D, TilemapCellLayout};
use glam::Vec3;

use crate::common::ffi_vec3;

const OVERLAY_KEY: &str = "acacia.tilemap3d.settings";
const MISSING: &str = "entity has no Tilemap3D";

/// Read the layout, stagger and auto-tile seed the calling script sees on `e`
/// (its own pending settings overlay during deferred dispatch, else `committed`).
pub(crate) fn observed_auto_tile_settings(e: Entity, committed: &Tilemap3D) -> (TilemapCellLayout, Stagger, u64) {
    let extract = |tilemap: &Tilemap3D| {
        (
            tilemap.cell_layout(),
            Stagger {
                axis: tilemap.stagger_axis(),
                index: tilemap.stagger_index(),
            },
            tilemap.auto_tile_seed(),
        )
    };
    is_deferred()
        .then(|| overlay_read_value::<Tilemap3D, _>(e, OVERLAY_KEY, extract))
        .flatten()
        .unwrap_or_else(|| extract(committed))
}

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

/// Read the tilemap's shadow casting mode: 0 = Off, 1 = On, 2 = TwoSided,
/// 3 = ShadowsOnly.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_shadow_casting_mode(
    entity: FfiEntity,
    out_shadow_casting_mode: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_shadow_casting_mode", out_shadow_casting_mode, |tilemap| {
            tilemap.shadow_casting_mode() as u8
        })
    })
}

/// Set the tilemap's shadow casting mode: 0 = Off, 1 = On, 2 = TwoSided,
/// 3 = ShadowsOnly.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_shadow_casting_mode(entity: FfiEntity, shadow_casting_mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(mode) = acacia_core::engine::shadow_casting_mode_from_u8(shadow_casting_mode) else {
            set_last_error(&format!("shadow casting mode {shadow_casting_mode} is not below 4"));
            return StatusCode::InvalidArgument;
        };
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_shadow_casting_mode(tilemap, mode),
            apply_tilemap_3d_shadow_casting_mode,
        )
    })
}

/// Read whether the tilemap receives shadows: 1 or 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_receive_shadows(
    entity: FfiEntity,
    out_receive_shadows: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_receive_shadows", out_receive_shadows, |tilemap| {
            u8::from(tilemap.receive_shadows())
        })
    })
}

/// Set whether the tilemap receives shadows: any non-zero value turns them on.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_receive_shadows(entity: FfiEntity, receive_shadows: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_receive_shadows(tilemap, receive_shadows != 0),
            apply_tilemap_3d_receive_shadows,
        )
    })
}

/// Read a byte setting of the tilemap into `out`.
fn read_code(
    entity: FfiEntity,
    name: &'static str,
    out: Out<'_, u8>,
    code: impl FnOnce(&Tilemap3D) -> u8,
) -> StatusCode {
    if out.is_null() {
        return report(name, ArgError::Null { len: None });
    }
    match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
        Ok(tilemap) => {
            out.write(code(&tilemap));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// The value byte `code` names, or `InvalidArgument` naming the setting.
fn decode<T: Copy>(name: &str, code: u8, values: &[T]) -> Result<T, StatusCode> {
    values.get(usize::from(code)).copied().ok_or_else(|| {
        set_last_error(&format!("{name} {code} is not below {}", values.len()));
        StatusCode::InvalidArgument
    })
}

const CELL_LAYOUTS: [TilemapCellLayout; 2] = [TilemapCellLayout::Square, TilemapCellLayout::Hexagonal];
const STAGGER_AXES: [TilemapStaggerAxis; 2] = [TilemapStaggerAxis::X, TilemapStaggerAxis::Y];
const STAGGER_INDICES: [TilemapStaggerIndex; 2] = [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even];

/// Read how the cells sit in the horizontal plane: 0 = Square, 1 = Hexagonal.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_cell_layout(entity: FfiEntity, out_cell_layout: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_cell_layout", out_cell_layout, |tilemap| {
            match tilemap.cell_layout() {
                TilemapCellLayout::Square => 0,
                TilemapCellLayout::Hexagonal => 1,
            }
        })
    })
}

/// Set how the cells sit in the horizontal plane: 0 = Square, 1 = Hexagonal.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_cell_layout(entity: FfiEntity, cell_layout: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cell_layout = match decode("cell layout", cell_layout, &CELL_LAYOUTS) {
            Ok(cell_layout) => cell_layout,
            Err(status) => return status,
        };
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_cell_layout(tilemap, cell_layout),
            apply_tilemap_3d_cell_layout,
        )
    })
}

/// Read the axis whose lines alternate on the hexagonal layout: 0 = X,
/// 1 = Y, which names the Z axis.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_stagger_axis(entity: FfiEntity, out_stagger_axis: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_stagger_axis", out_stagger_axis, |tilemap| {
            match tilemap.stagger_axis() {
                TilemapStaggerAxis::X => 0,
                TilemapStaggerAxis::Y => 1,
            }
        })
    })
}

/// Set the axis whose lines alternate on the hexagonal layout: 0 = X,
/// 1 = Y, which names the Z axis.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_stagger_axis(entity: FfiEntity, stagger_axis: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stagger_axis = match decode("stagger axis", stagger_axis, &STAGGER_AXES) {
            Ok(stagger_axis) => stagger_axis,
            Err(status) => return status,
        };
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_stagger_axis(tilemap, stagger_axis),
            apply_tilemap_3d_stagger_axis,
        )
    })
}

/// Read which lines of the hexagonal layout shift: 0 = Odd, 1 = Even.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_stagger_index(entity: FfiEntity, out_stagger_index: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(
            entity,
            "out_stagger_index",
            out_stagger_index,
            |tilemap| match tilemap.stagger_index() {
                TilemapStaggerIndex::Odd => 0,
                TilemapStaggerIndex::Even => 1,
            },
        )
    })
}

/// Set which lines of the hexagonal layout shift: 0 = Odd, 1 = Even.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_stagger_index(entity: FfiEntity, stagger_index: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stagger_index = match decode("stagger index", stagger_index, &STAGGER_INDICES) {
            Ok(stagger_index) => stagger_index,
            Err(status) => return status,
        };
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_stagger_index(tilemap, stagger_index),
            apply_tilemap_3d_stagger_index,
        )
    })
}

/// Read the length in local units of a hexagon's flat side along the
/// stagger axis.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_hex_side_length(
    entity: FfiEntity,
    out_hex_side_length: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_hex_side_length.is_null() {
            return report("out_hex_side_length", ArgError::Null { len: None });
        }
        match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
            Ok(tilemap) => {
                out_hex_side_length.write(tilemap.hex_side_length());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the length of a hexagon's flat side; it must be finite and not
/// below zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_hex_side_length(entity: FfiEntity, hex_side_length: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_hex_side_length(tilemap, hex_side_length),
            apply_tilemap_3d_hex_side_length,
        )
    })
}

/// Read the deterministic seed used by 3D auto-tile operations.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_get_auto_tile_seed(entity: FfiEntity, out_seed: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_seed.is_null() {
            return report("out_seed", ArgError::Null { len: None });
        }
        match read_component::<Tilemap3D>(Entity::from(entity), OVERLAY_KEY, MISSING) {
            Ok(tilemap) => {
                out_seed.write(tilemap.auto_tile_seed());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the deterministic seed used by 3D auto-tile operations.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_set_auto_tile_seed(entity: FfiEntity, seed: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Tilemap3D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING,
            |tilemap| check_tilemap_3d_auto_tile_seed(tilemap, seed),
            apply_tilemap_3d_auto_tile_seed,
        )
    })
}

//! FFI exports for a `Tilemap2D`'s cell layout: the projection, the stagger
//! axis and index, and the hex side length. A write applies through the
//! tilemap's own setters, so its colliders and drawn cells follow; during
//! script dispatch it defers like `acacia_tilemap2d_set_color`, and the
//! calling script reads its own pending values back.

use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::{Tilemap2D, TilemapProjection};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

use crate::common::{read_tilemap, update_tilemap};
use crate::overlays::{TilemapLayout, overlay_get_tilemap_layout, overlay_record_tilemap_layout};

/// The projections by their codes.
const PROJECTIONS: [TilemapProjection; 4] = [
    TilemapProjection::Orthogonal,
    TilemapProjection::Isometric,
    TilemapProjection::Staggered,
    TilemapProjection::Hexagonal,
];
const STAGGER_AXES: [TilemapStaggerAxis; 2] = [TilemapStaggerAxis::Y, TilemapStaggerAxis::X];
const STAGGER_INDICES: [TilemapStaggerIndex; 2] = [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even];

/// The layout the calling script sees: its own pending write during
/// deferred dispatch, else the tilemap's.
pub(super) fn observed_layout(e: Entity, tilemap: &Tilemap2D) -> TilemapLayout {
    is_deferred()
        .then(|| overlay_get_tilemap_layout(e))
        .flatten()
        .unwrap_or_else(|| TilemapLayout::of(tilemap))
}

/// Read the setting `code` picks from the layout the script sees into
/// `out`; a value with no code is `Unsupported`.
fn read_code<T>(
    entity: FfiEntity,
    name: &'static str,
    out: Out<'_, T>,
    code: impl FnOnce(TilemapLayout) -> Option<T>,
) -> StatusCode {
    if out.is_null() {
        return report(name, ArgError::Null { len: None });
    }
    match read_tilemap(entity, |e, tilemap| code(observed_layout(e, tilemap))) {
        Ok(Some(value)) => {
            out.write(value);
            StatusCode::Ok
        }
        Ok(None) => {
            set_last_error(&format!("{name} has no code"));
            StatusCode::Unsupported
        }
        Err(status) => status,
    }
}

/// Write one setting: `change` moves it in the layout the script sees, and
/// `apply` on the tilemap, now or at the flush.
fn write_layout(
    entity: FfiEntity,
    change: impl FnOnce(&mut TilemapLayout),
    apply: impl FnOnce(&mut Tilemap2D) + Send + Sync + 'static,
) -> StatusCode {
    let layout = read_tilemap(entity, |e, tilemap| {
        let mut layout = observed_layout(e, tilemap);
        change(&mut layout);
        layout
    });
    match layout {
        Ok(layout) => update_tilemap(entity, |e| overlay_record_tilemap_layout(e, layout), apply),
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

/// The code of `value` among `values`.
fn encode<T: PartialEq>(value: T, values: &[T]) -> Option<u8> {
    values
        .iter()
        .position(|known| *known == value)
        .and_then(|code| u8::try_from(code).ok())
}

/// Read the `Tilemap2D` projection: 0 = Orthogonal, 1 = Isometric,
/// 2 = Staggered, 3 = Hexagonal. During deferred dispatch the calling
/// script's own pending write is visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_projection(entity: FfiEntity, out_projection: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_projection", out_projection, |layout| {
            encode(layout.projection, &PROJECTIONS)
        })
    })
}

/// Set the `Tilemap2D` projection: 0 = Orthogonal, 1 = Isometric,
/// 2 = Staggered, 3 = Hexagonal.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_projection(entity: FfiEntity, projection: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let projection = match decode("projection", projection, &PROJECTIONS) {
            Ok(projection) => projection,
            Err(status) => return status,
        };
        write_layout(
            entity,
            |layout| layout.projection = projection,
            move |tilemap| tilemap.set_projection(projection),
        )
    })
}

/// Read the axis a staggered or hexagonal `Tilemap2D` shifts every other
/// line along: 0 = X, 1 = Y. During deferred dispatch the calling script's
/// own pending write is visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_stagger_axis(entity: FfiEntity, out_stagger_axis: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_stagger_axis", out_stagger_axis, |layout| {
            encode(layout.stagger_axis, &STAGGER_AXES)
        })
    })
}

/// Set the axis a staggered or hexagonal `Tilemap2D` shifts every other
/// line along: 0 = X, 1 = Y.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_stagger_axis(entity: FfiEntity, stagger_axis: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stagger_axis = match decode("stagger axis", stagger_axis, &STAGGER_AXES) {
            Ok(stagger_axis) => stagger_axis,
            Err(status) => return status,
        };
        write_layout(
            entity,
            |layout| layout.stagger_axis = stagger_axis,
            move |tilemap| tilemap.set_stagger_axis(stagger_axis),
        )
    })
}

/// Read which lines a staggered or hexagonal `Tilemap2D` shifts: 0 = Odd,
/// 1 = Even. During deferred dispatch the calling script's own pending write
/// is visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_stagger_index(entity: FfiEntity, out_stagger_index: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_stagger_index", out_stagger_index, |layout| {
            encode(layout.stagger_index, &STAGGER_INDICES)
        })
    })
}

/// Set which lines a staggered or hexagonal `Tilemap2D` shifts: 0 = Odd,
/// 1 = Even.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_stagger_index(entity: FfiEntity, stagger_index: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stagger_index = match decode("stagger index", stagger_index, &STAGGER_INDICES) {
            Ok(stagger_index) => stagger_index,
            Err(status) => return status,
        };
        write_layout(
            entity,
            |layout| layout.stagger_index = stagger_index,
            move |tilemap| tilemap.set_stagger_index(stagger_index),
        )
    })
}

/// Read the length in tileset pixels of a hexagonal `Tilemap2D`'s flat side
/// along the stagger axis. During deferred dispatch the calling script's own
/// pending write is visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_hex_side_length(
    entity: FfiEntity,
    out_hex_side_length: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_code(entity, "out_hex_side_length", out_hex_side_length, |layout| {
            Some(layout.hex_side_length)
        })
    })
}

/// Set the length in tileset pixels of a hexagonal `Tilemap2D`'s flat side
/// along the stagger axis; a length past the tile's extent on that axis
/// counts as that extent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_hex_side_length(entity: FfiEntity, hex_side_length: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_layout(
            entity,
            |layout| layout.hex_side_length = hex_side_length,
            move |tilemap| tilemap.set_hex_side_length(hex_side_length),
        )
    })
}

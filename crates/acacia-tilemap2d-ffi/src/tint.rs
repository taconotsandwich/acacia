//! FFI exports for tinting a `Tilemap2D`: a cell's tint palette index, the
//! palette and the layer color. A write is checked at call time through
//! `acacia_tilemap::engine::tilemap2d` and defers during script dispatch,
//! where the calling script reads its own pending values back.

use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::engine::tilemap2d::{
    apply_tilemap_2d_color, apply_tilemap_2d_tint_palette, check_tilemap_2d_color, check_tilemap_2d_tint_palette,
};
use acacia_tilemap::{Tilemap2D, TilemapTintError};
use glam::IVec2;

use crate::common::observed_tile;
use crate::overlays::{
    overlay_get_tilemap_color, overlay_read_tilemap_tint_palette, overlay_record_tilemap_color,
    overlay_record_tilemap_tile, overlay_record_tilemap_tint_palette,
};

const MISSING: &str = "entity has no Tilemap2D";

/// Colors a tint palette holds at most: one per `u8` cell tint index.
const TINT_PALETTE_CAPACITY: usize = u8::MAX as usize + 1;

/// Run `read` on the entity's `Tilemap2D`, reporting a dead entity, a
/// missing component or no world as the last error.
fn read_tilemap<T>(entity: FfiEntity, read: impl FnOnce(Entity, &Tilemap2D) -> T) -> Result<T, StatusCode> {
    let e = Entity::from(entity);
    read_component_or_report::<Tilemap2D, T>(e, MISSING, |tilemap| read(e, tilemap))
}

/// The value `check` accepts on the entity's `Tilemap2D`, or the status for
/// its refusal with the reason as the last error.
fn checked<V>(
    entity: FfiEntity,
    check: impl FnOnce(&Tilemap2D) -> Result<V, TilemapTintError>,
) -> Result<V, StatusCode> {
    read_tilemap(entity, |_, tilemap| check(tilemap))?.map_err(|error| {
        set_last_error(&error.to_string());
        StatusCode::InvalidArgument
    })
}

/// Apply `edit` to the entity's `Tilemap2D` now, or queue it during deferred
/// dispatch after `record` notes the pending value for the script's reads.
fn update_tilemap(
    entity: FfiEntity,
    record: impl FnOnce(Entity),
    edit: impl FnOnce(&mut Tilemap2D) + Send + Sync + 'static,
) -> StatusCode {
    let e = Entity::from(entity);
    let write = move |world: &mut World| {
        if world.is_alive(e)
            && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e)
        {
            edit(&mut tilemap);
        }
    };
    if is_deferred() {
        record(e);
        push_world_command(write);
        return StatusCode::Ok;
    }
    match with_world_mut(write) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Draw the tile at a cell with tint palette index `tint`; an empty cell, as
/// every cell outside the bounds is, is left unchanged. Defers like
/// `acacia_tilemap2d_set_tile` during script dispatch, with read-through via
/// `acacia_tilemap2d_get_tile`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_tint(entity: FfiEntity, x: i32, y: i32, tint: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cell = IVec2::new(x, y);
        let tile = match read_tilemap(entity, |e, tilemap| observed_tile(e, tilemap, cell)) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        if tile.is_empty() {
            return StatusCode::Ok;
        }
        update_tilemap(
            entity,
            |e| overlay_record_tilemap_tile(e, x, y, tile.with_tint(tint)),
            move |tilemap| tilemap.set_tint(cell, tint),
        )
    })
}

/// Read the layer's sRGB color, which every tile's color multiplies by.
/// During deferred dispatch the calling script's own pending write is
/// visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_get_color(entity: FfiEntity, out_color: Out<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_color.is_null() {
            return report("out_color", ArgError::Null { len: None });
        }
        let color = read_tilemap(entity, |e, tilemap| {
            is_deferred()
                .then(|| overlay_get_tilemap_color(e))
                .flatten()
                .unwrap_or_else(|| tilemap.color())
        });
        match color {
            Ok(color) => {
                out_color.write(color);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the layer's sRGB color; every channel must be finite and in `0..=1`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_set_color(entity: FfiEntity, color: In<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = match required(color) {
            Ok(color) => *color,
            Err(err) => return report("color", err),
        };
        let color = match checked(entity, |tilemap| check_tilemap_2d_color(tilemap, color)) {
            Ok(color) => color,
            Err(status) => return status,
        };
        update_tilemap(
            entity,
            |e| overlay_record_tilemap_color(e, color),
            move |tilemap| apply_tilemap_2d_color(tilemap, color),
        )
    })
}

/// Read the tint palette, index 0 first. `out_len` always receives its
/// length; the colors are copied into `out_colors` only when `capacity` holds
/// them all. During deferred dispatch the calling script's own pending write
/// is visible.
///
/// # Safety
///
/// `out_colors` must point to at least `capacity` writable colors; it may be
/// null for a length query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_get_tint_palette(
    entity: FfiEntity,
    out_colors: *mut Color,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_colors` as `capacity` writable colors, or null
        // to query the length.
        let out = match unsafe { query_out_slice(out_colors, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_colors", err),
        };
        let len = read_tilemap(entity, |e, tilemap| {
            let pending = is_deferred()
                .then(|| overlay_read_tilemap_tint_palette(e, |palette| copy_exact(out, palette).required))
                .flatten();
            pending.unwrap_or_else(|| copy_exact(out, tilemap.tint_palette()).required)
        });
        match len {
            Ok(len) => {
                out_len.write(len as i32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Replace the tint palette with the `len` colors at `colors`. Fails with
/// InvalidArgument for more than 256 colors, a first color other than white,
/// or a channel that is not finite or outside `0..=1`.
///
/// # Safety
///
/// `colors` must point to `len` readable colors; it may be null only when
/// `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_set_tint_palette(
    entity: FfiEntity,
    colors: *const Color,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if usize::try_from(len).is_ok_and(|len| len > TINT_PALETTE_CAPACITY) {
            set_last_error(&TilemapTintError::TooManyColors(len as usize).to_string());
            return StatusCode::InvalidArgument;
        }
        // SAFETY: C# passes `colors` as `len` readable colors, or null with a
        // zero length.
        let colors = match unsafe { slice(colors, len) } {
            Ok(colors) => colors,
            Err(err) => return report("colors", err),
        };
        let palette = match checked(entity, |tilemap| check_tilemap_2d_tint_palette(tilemap, colors)) {
            Ok(palette) => palette,
            Err(status) => return status,
        };
        let recorded = palette.clone();
        update_tilemap(
            entity,
            |e| overlay_record_tilemap_tint_palette(e, recorded),
            move |tilemap| apply_tilemap_2d_tint_palette(tilemap, palette),
        )
    })
}

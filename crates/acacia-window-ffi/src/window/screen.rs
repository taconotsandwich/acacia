//! The C ABI of what a phone's screen takes from a window and how it is
//! turned: the safe area, the display cutouts and the orientation.

use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::{ScreenOrientation, ScreenOrientations, WindowCommand, WindowState};

use super::{with_window_state_by_id, write_window_command};
use crate::ffi_types::{FfiWindowDisplayCutout, FfiWindowSafeArea};

fn screen_orientation_to_u8(orientation: ScreenOrientation) -> u8 {
    match orientation {
        ScreenOrientation::Portrait => 0,
        ScreenOrientation::PortraitUpsideDown => 1,
        ScreenOrientation::LandscapeLeft => 2,
        ScreenOrientation::LandscapeRight => 3,
    }
}

/// Write how far in from each edge the platform leaves a window free to draw,
/// in physical pixels.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_safe_area_by_id(
    window_id: u64,
    out_safe_area: Out<'_, FfiWindowSafeArea>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_safe_area.is_null() {
            return report("out_safe_area", ArgError::Null { len: None });
        }
        let Some(area) = with_window_state_by_id(window_id, |state| state.safe_area) else {
            return StatusCode::InvalidHandle;
        };
        out_safe_area.write(FfiWindowSafeArea {
            top: area.top,
            right: area.right,
            bottom: area.bottom,
            left: area.left,
        });
        StatusCode::Ok
    })
}

/// Write how many display cutouts a window has, and copy them when all of
/// them fit `capacity`: rectangles in physical pixels from the window's
/// top-left corner. A null `out_rects` or a `capacity` below the count copies
/// none, and the count says how many to make room for.
///
/// # Safety
///
/// `out_rects` must be null or point to at least `capacity` writable
/// `FfiWindowDisplayCutout` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_get_display_cutouts_by_id(
    window_id: u64,
    out_rects: *mut FfiWindowDisplayCutout,
    capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_rects` as `capacity` writable cutouts, or null to query the count.
        let out = match unsafe { query_out_slice(out_rects, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_rects", err),
        };
        let Some(cutouts) = with_window_state_by_id(window_id, display_cutouts) else {
            return StatusCode::InvalidHandle;
        };
        let copied = copy_exact(out, &cutouts);
        out_count.write(u32::try_from(copied.required).unwrap_or(u32::MAX));
        StatusCode::Ok
    })
}

fn display_cutouts(state: &WindowState) -> Vec<FfiWindowDisplayCutout> {
    state
        .display_cutouts
        .iter()
        .map(|cutout| FfiWindowDisplayCutout {
            x: cutout.x(),
            y: cutout.y(),
            width: cutout.width(),
            height: cutout.height(),
        })
        .collect()
}

/// Write how a window's screen is turned: 0 portrait, 1 portrait upside
/// down, 2 landscape left, 3 landscape right.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_orientation_by_id(window_id: u64, out_orientation: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_orientation.is_null() {
            return report("out_orientation", ArgError::Null { len: None });
        }
        let Some(orientation) = with_window_state_by_id(window_id, WindowState::orientation) else {
            return StatusCode::InvalidHandle;
        };
        out_orientation.write(screen_orientation_to_u8(orientation));
        StatusCode::Ok
    })
}

/// Write the orientations the platform lets a window's screen turn to, as
/// bits: 1 portrait, 2 portrait upside down, 4 landscape left, 8 landscape
/// right.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_allowed_orientations_by_id(window_id: u64, out_mask: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_mask.is_null() {
            return report("out_mask", ArgError::Null { len: None });
        }
        let Some(allowed) = with_window_state_by_id(window_id, |state| state.allowed_orientations) else {
            return StatusCode::InvalidHandle;
        };
        out_mask.write(allowed.bits());
        StatusCode::Ok
    })
}

/// Hold a window's screen to the orientations `mask` names, in the bits
/// `acacia_window_get_allowed_orientations_by_id` writes. A mask of no
/// orientation, or with a bit that names none, is refused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_allowed_orientations_by_id(window_id: u64, mask: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(allowed) = ScreenOrientations::from_bits(mask) else {
            set_last_error("invalid screen orientations");
            return StatusCode::InvalidArgument;
        };
        write_window_command(WindowCommand::SetAllowedOrientations {
            id: acacia_core::engine::window_id_from_raw(window_id),
            allowed,
        })
    })
}

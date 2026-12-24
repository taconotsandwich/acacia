//! The reader's UI text scale and reduced motion, as a script reads and sets
//! them through [`UIMediaPreferences`].

use core::convert::Infallible;

use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::{read_resource, write_resource};
use acacia_ui_mount::{UIMediaPreferences, engine};

use super::helpers::require_out;

const OVERLAY_KEY: &str = "ui_media_preferences";
const MISSING: &str = "UIMediaPreferences resource not found";

/// Write the text scale UI text is shown at to `out_scale`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_get_text_scale(out_scale: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_scale", &out_scale) {
            return status;
        }
        match read_resource::<UIMediaPreferences>(OVERLAY_KEY, MISSING) {
            Ok(preferences) => {
                out_scale.write(preferences.text_scale());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Show UI text at `scale` times its initial size until reset.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_set_text_scale(scale: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource(
            OVERLAY_KEY,
            MISSING,
            |current: &UIMediaPreferences| engine::check_set_text_scale(current, scale),
            engine::apply_set_text_scale,
        )
    })
}

/// Drop the text scale a script set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_reset_text_scale() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource::<UIMediaPreferences, (), Infallible>(
            OVERLAY_KEY,
            MISSING,
            |_| Ok(()),
            |preferences, ()| engine::apply_reset_text_scale(preferences),
        )
    })
}

/// Write 1 to `out_reduced` while motion is reduced, else 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_get_reduced_motion(out_reduced: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_reduced", &out_reduced) {
            return status;
        }
        match read_resource::<UIMediaPreferences>(OVERLAY_KEY, MISSING) {
            Ok(preferences) => {
                out_reduced.write(u8::from(preferences.reduced_motion()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Reduce motion while `reduced` is not 0, else not, until reset.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_set_reduced_motion(reduced: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource::<UIMediaPreferences, bool, Infallible>(
            OVERLAY_KEY,
            MISSING,
            |_| Ok(reduced != 0),
            engine::apply_set_reduced_motion,
        )
    })
}

/// Drop the reduced motion a script set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_media_preferences_reset_reduced_motion() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource::<UIMediaPreferences, (), Infallible>(
            OVERLAY_KEY,
            MISSING,
            |_| Ok(()),
            |preferences, ()| engine::apply_reset_reduced_motion(preferences),
        )
    })
}

use acacia_scripting_core::StatusCode;

use crate::AudioReflectSettings;
use crate::ffi::voice::with_audio_state_mut;

/// `enabled` zero turns reflections off and the other values still validate.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reflect_set_settings(
    enabled: u8,
    max_order: u8,
    max_reflections: u16,
    max_distance: f32,
    level_db: f32,
) -> StatusCode {
    with_audio_state_mut(|state| {
        state.set_reflection_settings(AudioReflectSettings {
            enabled: enabled != 0,
            max_order,
            max_reflections,
            max_distance,
            level_db,
        })
    })
}

macro_rules! with_reflect_exports {
    ($($exports:tt)*) => {
        use reflect::acacia_audio_reflect_set_settings;
        music::with_music_exports! {
            acacia_audio_reflect_set_settings,
            $($exports)*
        }
    };
}
pub(super) use with_reflect_exports;

#[cfg(test)]
#[path = "../../tests/ffi_reflect.rs"]
mod tests;

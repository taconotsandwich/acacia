use crate::ffi_types::{FfiAudioAmbisonicOptions, FfiAudioSpeakerLayout};
use acacia_audio_core::engine::RawId as _;
use acacia_core::{Quaternion, Vector3};
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::status_from_audio_error;
use crate::{conversions::channels, value::invalid};
use acacia_audio_core::{AudioChannelMixMatrix, AudioError, AudioVoiceId};
use acacia_audio_spatial::{AudioAmbisonicOptions, AudioAmbisonicSpace};

/// Copies the matrix gains into the caller's buffer, or writes nothing.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
unsafe fn write_matrix(result: Result<AudioChannelMixMatrix, AudioError>, gains: *mut f32, count: u32) -> StatusCode {
    let matrix = match result {
        Ok(matrix) => matrix,
        Err(error) => return status_from_audio_error(error),
    };
    if count as usize != matrix.gains().len() {
        return invalid("ambisonic matrix output has the wrong gain count");
    }
    // SAFETY: the caller's contract makes `gains` `count` writable floats
    // that nothing else touches during this call.
    let gains = match unsafe { abi::out_slice(gains, count) } {
        Ok(gains) => gains,
        Err(err) => return report("gains", err),
    };
    let _ = abi::copy_exact(gains, matrix.gains());
    StatusCode::Ok
}

/// Build a mono-to-first-order encoding matrix.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_encoding_matrix(
    format: u8,
    x: f32,
    y: f32,
    z: f32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let matrix = acacia_audio_core::engine::ambisonic_format_from_id(format)
            .and_then(|format| format.encoding_matrix(Vector3::new(x, y, z)));
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_matrix(matrix, gains, count) }
    })
}

/// Build a first-order channel-order and normalization conversion.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_conversion_matrix(
    source: u8,
    destination: u8,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let matrix = acacia_audio_core::engine::ambisonic_format_from_id(source).and_then(|source| {
            acacia_audio_core::engine::ambisonic_format_from_id(destination)
                .map(|destination| source.conversion_matrix(destination))
        });
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_matrix(matrix, gains, count) }
    })
}

/// Build an active first-order soundfield rotation.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_rotation_matrix(
    format: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let matrix = acacia_audio_core::engine::ambisonic_format_from_id(format)
            .and_then(|format| format.rotation_matrix(Quaternion::new(x, y, z, w)));
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_matrix(matrix, gains, count) }
    })
}

/// Decode first-order audio to a named speaker layout.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_decoding_matrix(
    format: u8,
    layout: In<'_, FfiAudioSpeakerLayout>,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layout = match channels::layout("layout", layout) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        let matrix = acacia_audio_core::engine::ambisonic_format_from_id(format)
            .and_then(|format| format.decoding_matrix(&layout));
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_matrix(matrix, gains, count) }
    })
}
/// Copies the soundfield settings a script passed, or `None` for null.
pub(crate) fn resolve(options: In<'_, FfiAudioAmbisonicOptions>) -> Result<Option<AudioAmbisonicOptions>, AudioError> {
    let Some(value) = options else {
        return Ok(None);
    };
    let space = match value.space {
        0 => AudioAmbisonicSpace::World,
        1 => AudioAmbisonicSpace::Listener,
        _ => {
            return Err(acacia_audio_core::channels::invalid(
                "ambisonic space must be world or listener",
            ));
        }
    };
    acacia_audio_spatial::engine::normalized_ambisonic_options(
        AudioAmbisonicOptions::default()
            .with_format(acacia_audio_core::engine::ambisonic_format_from_id(value.format)?)
            .with_space(space)
            .with_rotation(Quaternion::new(
                value.rotation_x,
                value.rotation_y,
                value.rotation_z,
                value.rotation_w,
            )),
    )
    .map(Some)
}

/// Read a voice's accepted ambisonic playback options, if it has any.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_ambisonic_options(
    voice: u32,
    options: Out<'_, FfiAudioAmbisonicOptions>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if options.is_null() {
            return report("options", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        let result = crate::read_audio(|audio| audio.voice_ambisonic_options(AudioVoiceId::from_raw(voice)))
            .and_then(|result| result.map_err(status_from_audio_error));
        match result {
            Ok(value) => {
                let resolved = value.unwrap_or_default();
                options.write(FfiAudioAmbisonicOptions {
                    format: resolved.format as u8,
                    space: resolved.space as u8,
                    rotation_x: resolved.rotation.x,
                    rotation_y: resolved.rotation.y,
                    rotation_z: resolved.rotation.z,
                    rotation_w: resolved.rotation.w,
                });
                present.write(u8::from(value.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Rotate a playing soundfield by a finite, nonzero quaternion.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_ambisonic_rotation(voice: u32, x: f32, y: f32, z: f32, w: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|audio| {
            audio.set_ambisonic_rotation(AudioVoiceId::from_raw(voice), glam::Quat::from_xyzw(x, y, z, w))
        })
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_ambisonics.rs"]
pub(crate) mod tests;

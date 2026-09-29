use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioSpeakerLayout, StatusCode};

use super::{channels, status_from_audio_error, value::invalid};
use crate::{AmbisonicFormat, AudioError, ChannelMixMatrix};

/// Copies the matrix gains into the caller's buffer, or writes nothing.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
unsafe fn write_matrix(
    result: Result<ChannelMixMatrix, AudioError>,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_encoding_matrix(
    format: u8,
    x: f32,
    y: f32,
    z: f32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    let matrix = AmbisonicFormat::from_id(format)
        .and_then(|format| format.encoding_matrix(glam::Vec3::new(x, y, z)));
    // SAFETY: the caller's contract covers `gains`.
    unsafe { write_matrix(matrix, gains, count) }
}

/// Build a first-order channel-order and normalization conversion.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_conversion_matrix(
    source: u8,
    destination: u8,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    let matrix = AmbisonicFormat::from_id(source).and_then(|source| {
        AmbisonicFormat::from_id(destination)
            .map(|destination| source.conversion_matrix(destination))
    });
    // SAFETY: the caller's contract covers `gains`.
    unsafe { write_matrix(matrix, gains, count) }
}

/// Build an active first-order soundfield rotation.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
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
    let matrix = AmbisonicFormat::from_id(format)
        .and_then(|format| format.rotation_matrix(glam::Quat::from_xyzw(x, y, z, w)));
    // SAFETY: the caller's contract covers `gains`.
    unsafe { write_matrix(matrix, gains, count) }
}

/// Decode first-order audio to a named speaker layout.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_ambisonic_decoding_matrix(
    format: u8,
    layout: In<'_, FfiAudioSpeakerLayout>,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    let layout = match channels::layout("layout", layout) {
        Ok(layout) => layout,
        Err(status) => return status,
    };
    let matrix =
        AmbisonicFormat::from_id(format).and_then(|format| format.decoding_matrix(&layout));
    // SAFETY: the caller's contract covers `gains`.
    unsafe { write_matrix(matrix, gains, count) }
}

#[cfg(test)]
#[path = "../tests/ffi_ambisonics.rs"]
mod tests;

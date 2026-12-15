use crate::conversions::IntoFfi;
use crate::conversions::channels::layout;
use crate::ffi_types::{FfiAudioMixMatrix, FfiAudioSpeakerLayout};
use crate::value::{invalid, status_from_audio_error};
use acacia_audio_core::{ChannelMixMatrix, ChannelMixMatrixInternal, MAX_AUDIO_CHANNELS, SpeakerLayout};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;

/// Whether `ptr` with `len` samples shares storage with `other`.
fn overlaps(ptr: *const f32, len: u32, other: &[f32]) -> bool {
    if len == 0 || other.is_empty() {
        return false;
    }
    let start = ptr.addr();
    let end = start.saturating_add((len as usize).saturating_mul(size_of::<f32>()));
    let other = other.as_ptr_range();
    start < other.end.addr() && other.start.addr() < end
}

/// Check that a speaker layout is valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_layout_validate(input: In<'_, FfiAudioSpeakerLayout>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| match layout("input", input) {
        Ok(_) => StatusCode::Ok,
        Err(status) => status,
    })
}

/// Build a speaker layout from a WAVE channel mask.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_layout_from_wave_mask(
    mask: u32,
    channels: u16,
    output: Out<'_, FfiAudioSpeakerLayout>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        match SpeakerLayout::from_wave_mask(mask, channels) {
            Ok(layout) => {
                output.write(IntoFfi::into_ffi(&layout));
                StatusCode::Ok
            }
            Err(error) => status_from_audio_error(error),
        }
    })
}

/// Read the WAVE channel mask of a speaker layout, if it has one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_layout_get_wave_mask(
    input: In<'_, FfiAudioSpeakerLayout>,
    mask: Out<'_, u32>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let layout = match layout("input", input) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        if mask.is_null() {
            return report("mask", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        let result = layout.wave_mask();
        mask.write(result.unwrap_or(0));
        present.write(u8::from(result.is_some()));
        StatusCode::Ok
    })
}

/// # Safety
///
/// `gains` is null or points to `capacity` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mix_matrix_default(
    input: In<'_, FfiAudioSpeakerLayout>,
    output: In<'_, FfiAudioSpeakerLayout>,
    gains: *mut f32,
    capacity: u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let input = match layout("input", input) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        let output = match layout("output", output) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        // SAFETY: the caller's contract makes `gains` `capacity` writable floats
        // that nothing else touches during this call.
        let gains = match unsafe { abi::out_slice(gains, capacity) } {
            Ok(gains) => gains,
            Err(err) => return report("gains", err),
        };
        if gains.len() != input.channels() * output.channels() {
            return invalid("default matrix requires exactly input channels times output channels writable gains");
        }
        let matrix = ChannelMixMatrix::for_layouts(&input, &output);
        let _ = abi::copy_exact(gains, matrix.gains());
        StatusCode::Ok
    })
}

/// # Safety
///
/// The matrix gains hold `gain_count` readable floats, `input` holds
/// `input_samples` readable floats and `output` holds `output_samples`
/// writable floats. `output` overlaps neither `input` nor the gains.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mix_matrix_process(
    matrix: In<'_, FfiAudioMixMatrix>,
    input: *const f32,
    input_samples: u32,
    output: *mut f32,
    output_samples: u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let matrix = match abi::required(matrix) {
            Ok(matrix) => *matrix,
            Err(err) => return report("matrix", err),
        };
        if matrix.gain_count as usize > MAX_AUDIO_CHANNELS * MAX_AUDIO_CHANNELS {
            return invalid("matrix exceeds channel capacity");
        }
        // SAFETY: the caller's contract makes the matrix gains `gain_count`
        // readable floats for the length of this call.
        let gains = match unsafe { abi::slice(matrix.gains, matrix.gain_count) } {
            Ok(gains) => gains,
            Err(err) => return report("gains", err),
        };
        // SAFETY: the caller's contract makes `input` `input_samples` readable
        // floats for the length of this call.
        let input = match unsafe { abi::slice(input, input_samples) } {
            Ok(input) => input,
            Err(err) => return report("input", err),
        };
        if overlaps(output, output_samples, gains) || overlaps(output, output_samples, input) {
            return invalid("matrix output overlaps input or gain storage");
        }
        // SAFETY: the caller's contract makes `output` `output_samples` writable
        // floats, and the check above proved it shares no storage with `input` or
        // the gains.
        let output = match unsafe { abi::slice_mut(output, output_samples) } {
            Ok(output) => output,
            Err(err) => return report("output", err),
        };
        match ChannelMixMatrix::process_gains(matrix.input_channels, matrix.output_channels, gains, input, output) {
            Ok(()) => StatusCode::Ok,
            Err(error) => status_from_audio_error(error),
        }
    })
}

#[cfg(test)]
#[path = "tests/channels.rs"]
mod tests;

use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioMixMatrix, FfiAudioSpeakerLayout, StatusCode};

use super::{status_from_audio_error, value::invalid};
use crate::{ChannelMixMatrix, Speaker, SpeakerLayout};

/// Copies the mix matrix a script passed, or `None` for a null matrix.
///
/// # Safety
///
/// A non-null `matrix` has gains that are null or point to `gain_count`
/// readable floats.
pub(super) unsafe fn resolve_matrix(
    matrix: In<'_, FfiAudioMixMatrix>,
) -> Result<Option<ChannelMixMatrix>, crate::AudioError> {
    let Some(matrix) = matrix else {
        return Ok(None);
    };
    if matrix.gain_count as usize > crate::MAX_AUDIO_CHANNELS * crate::MAX_AUDIO_CHANNELS {
        return Err(crate::channels::invalid("matrix exceeds channel capacity"));
    }
    // SAFETY: the caller's contract covers the gain array.
    let gains = unsafe { abi::slice(matrix.gains, matrix.gain_count) }.map_err(|_| {
        crate::channels::invalid("matrix gain storage is null, misaligned, or too large")
    })?;
    ChannelMixMatrix::new(
        matrix.input_channels,
        matrix.output_channels,
        gains.to_vec(),
    )
    .map(Some)
}

impl TryFrom<FfiAudioSpeakerLayout> for SpeakerLayout {
    type Error = crate::AudioError;

    fn try_from(value: FfiAudioSpeakerLayout) -> Result<Self, Self::Error> {
        if value.speaker_count == 0 {
            return Self::discrete(value.channels);
        }
        if value.speaker_count != value.channels
            || usize::from(value.speaker_count) > Speaker::ALL.len()
        {
            return Err(crate::channels::invalid(
                "speaker count must equal channel count and be at most 18",
            ));
        }
        Self::new(
            value.speakers[..usize::from(value.speaker_count)]
                .iter()
                .map(|id| Speaker::from_id(*id))
                .collect::<Result<_, _>>()?,
        )
    }
}

impl From<&SpeakerLayout> for FfiAudioSpeakerLayout {
    fn from(layout: &SpeakerLayout) -> Self {
        let mut value = Self {
            channels: layout.channels() as u16,
            speaker_count: 0,
            speakers: [0; 18],
        };
        if let Some(speakers) = layout.speakers() {
            value.speaker_count = speakers.len() as u16;
            for (destination, speaker) in value.speakers.iter_mut().zip(speakers) {
                *destination = *speaker as u8;
            }
        }
        value
    }
}

pub(super) fn layout(
    arg: &'static str,
    value: In<'_, FfiAudioSpeakerLayout>,
) -> Result<SpeakerLayout, StatusCode> {
    let value = abi::required(value).map_err(|err| report(arg, err))?;
    SpeakerLayout::try_from(*value).map_err(status_from_audio_error)
}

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
    match layout("input", input) {
        Ok(_) => StatusCode::Ok,
        Err(status) => status,
    }
}

/// Build a speaker layout from a WAVE channel mask.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_layout_from_wave_mask(
    mask: u32,
    channels: u16,
    output: Out<'_, FfiAudioSpeakerLayout>,
) -> StatusCode {
    if output.is_null() {
        return report("output", ArgError::Null { len: None });
    }
    match SpeakerLayout::from_wave_mask(mask, channels) {
        Ok(layout) => {
            output.write(FfiAudioSpeakerLayout::from(&layout));
            StatusCode::Ok
        }
        Err(error) => status_from_audio_error(error),
    }
}

/// Read the WAVE channel mask of a speaker layout, if it has one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_layout_get_wave_mask(
    input: In<'_, FfiAudioSpeakerLayout>,
    mask: Out<'_, u32>,
    present: Out<'_, u8>,
) -> StatusCode {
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
        return invalid(
            "default matrix requires exactly input channels times output channels writable gains",
        );
    }
    let matrix = ChannelMixMatrix::for_layouts(&input, &output);
    let _ = abi::copy_exact(gains, matrix.gains());
    StatusCode::Ok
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
    let matrix = match abi::required(matrix) {
        Ok(matrix) => *matrix,
        Err(err) => return report("matrix", err),
    };
    if matrix.gain_count as usize > crate::MAX_AUDIO_CHANNELS * crate::MAX_AUDIO_CHANNELS {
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
    let result =
        crate::channels::matrix::validate(matrix.input_channels, matrix.output_channels, gains)
            .and_then(|()| {
                crate::channels::matrix::process(
                    usize::from(matrix.input_channels),
                    usize::from(matrix.output_channels),
                    gains,
                    input,
                    output,
                )
            });
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => status_from_audio_error(error),
    }
}

#[cfg(test)]
#[path = "../tests/ffi_channels.rs"]
mod tests;

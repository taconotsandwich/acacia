use crate::ffi_types::FfiAudioMixMatrix;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource;

use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::value::invalid;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;

/// Replace a voice's mix matrix; a null matrix restores default mixing.
///
/// # Safety
///
/// A non-null `matrix` has gains that are null or point to `gain_count`
/// readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_set_mix_matrix(
    voice: u32,
    matrix: In<'_, FfiAudioMixMatrix>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes the matrix gains as this export's contract
        // states.
        let matrix = match unsafe { crate::conversions::channels::resolve_matrix(matrix) } {
            Ok(matrix) => matrix,
            Err(error) => return status_from_audio_error(error),
        };
        with_audio_state_mut(|audio| audio.set_voice_mix_matrix(VoiceId(voice), matrix.as_ref()))
    })
}

/// Read the channel counts of a voice's mix matrix, if it has one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_mix_matrix_info(
    voice: u32,
    inputs: Out<'_, u16>,
    outputs: Out<'_, u16>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if inputs.is_null() {
            return report("inputs", ArgError::Null { len: None });
        }
        if outputs.is_null() {
            return report("outputs", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        let result = read_resource::<AudioState, _>(|audio| {
            audio
                .voice_mix_matrix(VoiceId(voice))
                .map(|matrix| matrix.map(|matrix| (matrix.input_channels() as u16, matrix.output_channels() as u16)))
        })
        .and_then(|result| result.map_err(status_from_audio_error));
        match result {
            Ok(result) => {
                let (input, output) = result.unwrap_or_default();
                inputs.write(input);
                outputs.write(output);
                present.write(u8::from(result.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Copy the gains of a voice's mix matrix; `count` must match its size.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_get_mix_matrix_gains(
    voice: u32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller's contract makes `gains` `count` writable floats
        // that nothing else touches during this call.
        let slots = match unsafe { abi::out_slice(gains, count) } {
            Ok(slots) => slots,
            Err(err) => return report("gains", err),
        };
        let result = read_resource::<AudioState, _>(|audio| {
            let matrix = audio
                .voice_mix_matrix(VoiceId(voice))
                .map_err(status_from_audio_error)?
                .ok_or_else(|| invalid("voice uses default mixing"))?;
            if slots.len() != matrix.gains().len() {
                return Err(invalid("voice matrix dimensions changed or gain capacity is incorrect"));
            }
            let _ = abi::copy_exact(slots, matrix.gains());
            Ok(())
        })
        .and_then(|result| result);
        match result {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

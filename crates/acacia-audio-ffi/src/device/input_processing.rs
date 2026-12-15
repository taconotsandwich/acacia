use crate::ffi_types::{FfiAudioInputProcessingCapabilities, FfiAudioInputProcessingStatus};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;

use super::{input, status_from_audio_error};
use crate::value;
use acacia_audio_io::AudioInput;
use acacia_audio_mixer::{input::processing::AudioInputProcessingMode, input::processing::AudioInputProcessingOptions};

pub(super) fn options(echo: u8, noise: u8, gain: u8) -> Result<AudioInputProcessingOptions, StatusCode> {
    fn mode(value: u8) -> Result<AudioInputProcessingMode, StatusCode> {
        match value {
            0 => Ok(AudioInputProcessingMode::Disabled),
            1 => Ok(AudioInputProcessingMode::Preferred),
            2 => Ok(AudioInputProcessingMode::Required),
            3 => Ok(AudioInputProcessingMode::RequireDisabled),
            _ => Err(value::invalid("input processing mode must be in 0..=3")),
        }
    }
    Ok(AudioInputProcessingOptions {
        echo_cancellation: mode(echo)?,
        noise_suppression: mode(noise)?,
        automatic_gain_control: mode(gain)?,
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_processing_capabilities(
    out: Out<'_, FfiAudioInputProcessingCapabilities>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = AudioInput::processing_capabilities()
            .map(|value| FfiAudioInputProcessingCapabilities {
                echo_cancellation: u8::from(value.echo_cancellation),
                noise_suppression: u8::from(value.noise_suppression),
                automatic_gain_control: u8::from(value.automatic_gain_control),
            })
            .map_err(status_from_audio_error);
        value::write(out, result)
    })
}

/// Return 1 with actual processing settings, 0 for an idle session, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_processing_status(
    session: u64,
    out: Out<'_, FfiAudioInputProcessingStatus>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let result = input::read(session, |input| {
            input.processing_status().map(|value| FfiAudioInputProcessingStatus {
                echo_cancellation: value.echo_cancellation as u8,
                noise_suppression: value.noise_suppression as u8,
                automatic_gain_control: value.automatic_gain_control as u8,
            })
        });
        value::write_optional(out, result)
    })
}

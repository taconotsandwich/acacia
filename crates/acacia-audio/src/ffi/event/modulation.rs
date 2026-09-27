use super::{mutate, read};
use crate::AudioEventId;
use crate::ffi::{modulation, value};
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::{FfiAudioVolumeModulator, StatusCode};

/// Replaces the event's modulator in `slot`; a null `modulator` clears it.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_volume_modulator(
    event: u32,
    slot: u32,
    modulator: In<'_, FfiAudioVolumeModulator>,
) -> StatusCode {
    let modulator = match modulator.copied().map(modulation::resolve) {
        None => None,
        Some(Ok(value)) => value,
        Some(Err(error)) => return error,
    };
    mutate(|events| events.set_volume_modulator(AudioEventId(event), slot as usize, modulator))
}

/// Writes the event's modulator in `slot` to `out`. Kind zero means an empty
/// slot.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_volume_modulator(
    event: u32,
    slot: u32,
    out: Out<'_, FfiAudioVolumeModulator>,
) -> StatusCode {
    value::write(
        out,
        read(|events| events.volume_modulator(AudioEventId(event), slot as usize))
            .map(modulation::encode),
    )
}

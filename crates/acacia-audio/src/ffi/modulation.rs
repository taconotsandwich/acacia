use super::{status_from_audio_error, value};
use crate::{AudioState, LfoWaveform, VoiceId, VolumeModulator};
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiAudioVolumeModulator, StatusCode};

pub(super) fn resolve(
    value: FfiAudioVolumeModulator,
) -> Result<Option<VolumeModulator>, StatusCode> {
    Ok(Some(match value.kind {
        0 => return Ok(None),
        1 => VolumeModulator::Lfo {
            waveform: match value.waveform {
                0 => LfoWaveform::Sine,
                1 => LfoWaveform::Triangle,
                2 => LfoWaveform::Saw,
                3 => LfoWaveform::Square,
                _ => return Err(value::invalid("invalid LFO waveform")),
            },
            frequency_hz: value.rate_hz,
            phase: value.phase,
            min: value.min,
            max: value.max,
        },
        2 => VolumeModulator::Ahdsr {
            attack: value.attack,
            hold: value.hold,
            decay: value.decay,
            sustain: value.sustain,
            release: value.release,
        },
        3 => VolumeModulator::Random {
            min: value.min,
            max: value.max,
            rate_hz: value.rate_hz,
            seed: value.seed,
        },
        _ => return Err(value::invalid("invalid volume modulator kind")),
    }))
}

pub(super) fn encode(value: Option<VolumeModulator>) -> FfiAudioVolumeModulator {
    match value {
        None => empty(),
        Some(VolumeModulator::Lfo {
            waveform,
            frequency_hz,
            phase,
            min,
            max,
        }) => FfiAudioVolumeModulator {
            kind: 1,
            waveform: waveform as u8,
            rate_hz: frequency_hz,
            phase,
            min,
            max,
            ..empty()
        },
        Some(VolumeModulator::Ahdsr {
            attack,
            hold,
            decay,
            sustain,
            release,
        }) => FfiAudioVolumeModulator {
            kind: 2,
            attack,
            hold,
            decay,
            sustain,
            release,
            ..empty()
        },
        Some(VolumeModulator::Random {
            min,
            max,
            rate_hz,
            seed,
        }) => FfiAudioVolumeModulator {
            kind: 3,
            min,
            max,
            rate_hz,
            seed,
            ..empty()
        },
    }
}

/// Replaces the modulator in `slot`; a null `modulator` clears it.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_volume_modulator(
    voice: u32,
    slot: u32,
    modulator: In<'_, FfiAudioVolumeModulator>,
) -> StatusCode {
    let modulator = match modulator.copied().map(resolve) {
        None => None,
        Some(Ok(value)) => value,
        Some(Err(error)) => return error,
    };
    super::voice::with_audio_state_mut(|audio| {
        audio.set_volume_modulator(VoiceId(voice), slot as usize, modulator)
    })
}

/// Writes the modulator in `slot` to `out`. Kind zero means an empty slot.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_volume_modulator(
    voice: u32,
    slot: u32,
    out: Out<'_, FfiAudioVolumeModulator>,
) -> StatusCode {
    let result = read_resource_optional::<AudioState, _>(|audio| {
        audio.volume_modulator(VoiceId(voice), slot as usize)
    })
    .flatten()
    .ok_or_else(|| {
        acacia_scripting_core::error_buffer::set_last_error(
            "AudioState resource or world not found",
        );
        StatusCode::InternalError
    })
    .and_then(|result| result.map_err(status_from_audio_error))
    .map(encode);
    value::write(out, result)
}

fn empty() -> FfiAudioVolumeModulator {
    FfiAudioVolumeModulator {
        seed: 0,
        kind: 0,
        waveform: 0,
        reserved: 0,
        min: 0.0,
        max: 0.0,
        rate_hz: 0.0,
        phase: 0.0,
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 0.0,
        release: 0.0,
    }
}

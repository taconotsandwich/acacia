use super::{status_from_audio_error, value};
use crate::{AudioState, LfoWaveform, ModulationTarget, Modulator, ModulatorSource, VoiceId};
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiAudioModulator, StatusCode};

pub(super) fn resolve(value: FfiAudioModulator) -> Result<Option<Modulator>, StatusCode> {
    if value.kind == 0 {
        return Ok(None);
    }
    let target = match value.target {
        0 => ModulationTarget::Volume,
        1 => ModulationTarget::Pitch,
        2 => ModulationTarget::SendLevel {
            bus: crate::BusId(value.target_bus),
            tap: super::routing::tap(value.target_pre_fader).map_err(status_from_audio_error)?,
        },
        3 => ModulationTarget::EffectParameter {
            slot: usize::from(value.target_slot),
            kind: crate::DspEffectKind::try_from(value.target_effect)
                .map_err(status_from_audio_error)?,
            index: usize::from(value.target_parameter),
            amount: value.amount,
        },
        _ => return Err(value::invalid("invalid modulator target")),
    };
    Ok(Some(Modulator {
        target,
        source: match value.kind {
            1 => ModulatorSource::Lfo {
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
            2 => ModulatorSource::Ahdsr {
                attack: value.attack,
                hold: value.hold,
                decay: value.decay,
                sustain: value.sustain,
                release: value.release,
            },
            3 => ModulatorSource::Random {
                min: value.min,
                max: value.max,
                rate_hz: value.rate_hz,
                seed: value.seed,
            },
            _ => return Err(value::invalid("invalid modulator kind")),
        },
    }))
}

pub(super) fn encode(value: Option<Modulator>) -> FfiAudioModulator {
    let Some(value) = value else {
        return empty();
    };
    let (target, target_bus, target_pre_fader) = match value.target {
        ModulationTarget::Volume => (0, 0, 0),
        ModulationTarget::Pitch => (1, 0, 0),
        ModulationTarget::EffectParameter { .. } => (3, 0, 0),
        ModulationTarget::SendLevel { bus, tap } => {
            (2, bus.0, u8::from(tap == crate::SendTap::PreFader))
        }
    };
    let encoded = match value.source {
        ModulatorSource::Lfo {
            waveform,
            frequency_hz,
            phase,
            min,
            max,
        } => FfiAudioModulator {
            kind: 1,
            waveform: waveform as u8,
            rate_hz: frequency_hz,
            phase,
            min,
            max,
            ..empty()
        },
        ModulatorSource::Ahdsr {
            attack,
            hold,
            decay,
            sustain,
            release,
        } => FfiAudioModulator {
            kind: 2,
            attack,
            hold,
            decay,
            sustain,
            release,
            ..empty()
        },
        ModulatorSource::Random {
            min,
            max,
            rate_hz,
            seed,
        } => FfiAudioModulator {
            kind: 3,
            min,
            max,
            rate_hz,
            seed,
            ..empty()
        },
    };
    let (target_slot, target_effect, target_parameter, amount) = match value.target {
        ModulationTarget::EffectParameter {
            slot,
            kind,
            index,
            amount,
        } => (slot as u8, kind as u8, index as u16, amount),
        _ => (0, 0, 0, 0.0),
    };
    FfiAudioModulator {
        target,
        target_bus,
        target_pre_fader,
        target_slot,
        target_effect,
        target_parameter,
        amount,
        ..encoded
    }
}

/// Replaces the modulator in `slot`; a null `modulator` clears it.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_modulator(
    voice: u32,
    slot: u32,
    modulator: In<'_, FfiAudioModulator>,
) -> StatusCode {
    let modulator = match modulator.copied().map(resolve) {
        None => None,
        Some(Ok(value)) => value,
        Some(Err(error)) => return error,
    };
    super::voice::with_audio_state_mut(|audio| {
        audio.set_modulator(VoiceId(voice), slot as usize, modulator)
    })
}

/// Writes the modulator in `slot` to `out`. Kind zero means an empty slot.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_modulator(
    voice: u32,
    slot: u32,
    out: Out<'_, FfiAudioModulator>,
) -> StatusCode {
    let result = read_resource_optional::<AudioState, _>(|audio| {
        audio.modulator(VoiceId(voice), slot as usize)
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

fn empty() -> FfiAudioModulator {
    FfiAudioModulator {
        seed: 0,
        kind: 0,
        waveform: 0,
        target: 0,
        target_slot: 0,
        target_effect: 0,
        target_parameter: 0,
        amount: 0.0,
        target_bus: 0,
        target_pre_fader: 0,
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

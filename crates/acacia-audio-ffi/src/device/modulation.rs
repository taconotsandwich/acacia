use super::status_from_audio_error;
use crate::ffi_types::FfiAudioModulator;
use crate::value;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::AudioState;
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_voice::voice::modulation::{
    AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget, AudioModulator,
};
use acacia_ffi_abi::In;
use acacia_scripting_core::StatusCode;

/// The modulator a script passed; null or kind zero clears the slot.
pub fn resolve_optional(modulator: In<'_, FfiAudioModulator>) -> Result<Option<AudioModulator>, StatusCode> {
    modulator.map_or(Ok(None), |value| resolve(*value))
}
pub(crate) fn resolve(value: FfiAudioModulator) -> Result<Option<AudioModulator>, StatusCode> {
    if value.kind == 0 {
        return Ok(None);
    }
    let target = match value.target {
        0 => AudioModulationTarget::Volume,
        1 => AudioModulationTarget::PlaybackRate,
        4 => AudioModulationTarget::Pan,
        5 => AudioModulationTarget::Transposition { amount: value.amount },
        2 => AudioModulationTarget::SendLevel {
            bus: acacia_audio_core::AudioBusId::from_raw(value.target_bus),
            tap: super::routing::tap(value.target_pre_fader).map_err(status_from_audio_error)?,
        },
        3 => AudioModulationTarget::EffectParameter {
            slot: usize::from(value.target_slot),
            parameter: acacia_audio_effects::AudioEffectParameterId::from_code(value.target_parameter)
                .map_err(status_from_audio_error)?,
            amount: value.amount,
        },
        _ => return Err(value::invalid("invalid modulator target")),
    };
    let combination = match value.combination {
        0 => AudioModulationCombination::Multiply,
        1 => AudioModulationCombination::Add,
        2 => AudioModulationCombination::Replace,
        _ => return Err(value::invalid("invalid modulator combination")),
    };
    Ok(Some(match value.kind {
        1 => AudioModulator::Lfo {
            waveform: match value.waveform {
                0 => AudioLfoWaveform::Sine,
                1 => AudioLfoWaveform::Triangle,
                2 => AudioLfoWaveform::Saw,
                3 => AudioLfoWaveform::Square,
                _ => return Err(value::invalid("invalid LFO waveform")),
            },
            frequency_hz: value.rate_hz,
            min: value.min,
            max: value.max,
            phase: value.phase,
            target,
            combination,
        },
        2 => AudioModulator::Ahdsr {
            attack_seconds: value.attack,
            hold_seconds: value.hold,
            decay_seconds: value.decay,
            sustain: value.sustain,
            release_seconds: value.release,
            target,
            combination,
        },
        3 => AudioModulator::Random {
            min: value.min,
            max: value.max,
            rate_hz: value.rate_hz,
            seed: value.seed,
            target,
            combination,
        },
        4 if value.source_inverted <= 1 => AudioModulator::Sidechain {
            key_bus: acacia_audio_core::AudioBusId::from_raw(value.source_bus),
            floor_db: value.floor_db,
            ceiling_db: value.ceiling_db,
            attack_seconds: value.attack,
            release_seconds: value.release,
            min: value.min,
            max: value.max,
            inverted: value.source_inverted != 0,
            target,
            combination,
        },
        _ => return Err(value::invalid("invalid modulator kind")),
    }))
}

pub fn encode(value: Option<AudioModulator>) -> FfiAudioModulator {
    let Some(value) = value else {
        return empty();
    };
    let (target, target_bus, target_pre_fader) = match value.target() {
        AudioModulationTarget::Volume => (0, 0, 0),
        AudioModulationTarget::PlaybackRate => (1, 0, 0),
        AudioModulationTarget::Pan => (4, 0, 0),
        AudioModulationTarget::Transposition { .. } => (5, 0, 0),
        AudioModulationTarget::EffectParameter { .. } => (3, 0, 0),
        AudioModulationTarget::SendLevel { bus, tap } => (
            2,
            bus.raw(),
            u8::from(tap == acacia_audio_clock::AudioSendTap::PreFader),
        ),
        _ => (0, 0, 0),
    };
    let encoded = match value {
        AudioModulator::Sidechain {
            key_bus,
            floor_db,
            ceiling_db,
            attack_seconds: attack,
            release_seconds: release,
            min,
            max,
            inverted,
            ..
        } => FfiAudioModulator {
            kind: 4,
            source_bus: key_bus.raw(),
            source_inverted: u8::from(inverted),
            attack,
            release,
            floor_db,
            ceiling_db,
            min,
            max,
            ..empty()
        },
        AudioModulator::Lfo {
            waveform,
            frequency_hz,
            min,
            max,
            phase,
            ..
        } => FfiAudioModulator {
            kind: 1,
            waveform: waveform as u8,
            rate_hz: frequency_hz,
            phase,
            min,
            max,
            ..empty()
        },
        AudioModulator::Ahdsr {
            attack_seconds: attack,
            hold_seconds: hold,
            decay_seconds: decay,
            sustain,
            release_seconds: release,
            ..
        } => FfiAudioModulator {
            kind: 2,
            attack,
            hold,
            decay,
            sustain,
            release,
            ..empty()
        },
        AudioModulator::Random {
            min,
            max,
            rate_hz,
            seed,
            ..
        } => FfiAudioModulator {
            kind: 3,
            min,
            max,
            rate_hz,
            seed,
            ..empty()
        },
        _ => empty(),
    };
    let (target_slot, target_parameter, amount) = match value.target() {
        AudioModulationTarget::EffectParameter {
            slot,
            parameter,
            amount,
        } => (slot as u8, parameter.code(), amount),
        AudioModulationTarget::Transposition { amount } => (0, 0, amount),
        _ => (0, 0, 0.0),
    };
    FfiAudioModulator {
        target,
        combination: value.combination() as u8,
        target_bus,
        target_pre_fader,
        target_slot,
        target_parameter,
        amount,
        ..encoded
    }
}

fn empty() -> FfiAudioModulator {
    FfiAudioModulator {
        combination: 0,
        source_bus: 0,
        source_inverted: 0,
        floor_db: 0.0,
        ceiling_db: 0.0,
        seed: 0,
        kind: 0,
        waveform: 0,
        target: 0,
        target_slot: 0,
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

/// Fixed sidechain modulation key delay in DSP samples, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_modulation_latency_frames() -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::read_audio(AudioState::modulation_latency_frames).map_or_else(
            |_| {
                acacia_scripting_core::error_buffer::set_last_error("AudioState resource or world not found");
                -1
            },
            |frames| frames as i32,
        )
    })
}

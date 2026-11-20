use super::*;
use acacia_scripting_core::{FfiMidiArticulation, FfiMidiEnvelope};

fn resolve_envelope(value: FfiMidiEnvelope) -> crate::MidiEnvelope {
    crate::MidiEnvelope {
        attack_seconds: value.attack_seconds,
        decay_seconds: value.decay_seconds,
        sustain: value.sustain,
        release_seconds: value.release_seconds,
        velocity_attack_cents: value.velocity_attack_cents,
        key_decay_cents: value.key_decay_cents,
    }
}

fn envelope_info(value: crate::MidiEnvelope) -> FfiMidiEnvelope {
    FfiMidiEnvelope {
        attack_seconds: value.attack_seconds,
        decay_seconds: value.decay_seconds,
        sustain: value.sustain,
        release_seconds: value.release_seconds,
        velocity_attack_cents: value.velocity_attack_cents,
        key_decay_cents: value.key_decay_cents,
    }
}

pub(super) fn resolve_articulation(
    value: FfiMidiArticulation,
) -> Result<crate::MidiArticulation, StatusCode> {
    let value = crate::MidiArticulation {
        amplitude: resolve_envelope(value.amplitude),
        pitch: resolve_envelope(value.pitch),
        pitch_envelope_cents: value.pitch_envelope_cents,
        pan: value.pan,
        lfo_hz: value.lfo_hz,
        lfo_delay_seconds: value.lfo_delay_seconds,
        lfo_pitch_cents: value.lfo_pitch_cents,
        lfo_gain_db: value.lfo_gain_db,
        mod_wheel_pitch_cents: value.mod_wheel_pitch_cents,
        mod_wheel_gain_db: value.mod_wheel_gain_db,
        key_tracking: flag(value.key_tracking)?,
    };
    value.validate().map_err(status_from_audio_error)?;
    Ok(value)
}

pub(super) fn articulation_info(value: crate::MidiArticulation) -> FfiMidiArticulation {
    FfiMidiArticulation {
        amplitude: envelope_info(value.amplitude),
        pitch: envelope_info(value.pitch),
        pitch_envelope_cents: value.pitch_envelope_cents,
        pan: value.pan,
        lfo_hz: value.lfo_hz,
        lfo_delay_seconds: value.lfo_delay_seconds,
        lfo_pitch_cents: value.lfo_pitch_cents,
        lfo_gain_db: value.lfo_gain_db,
        mod_wheel_pitch_cents: value.mod_wheel_pitch_cents,
        mod_wheel_gain_db: value.mod_wheel_gain_db,
        key_tracking: u8::from(value.key_tracking),
    }
}

/// Checks that `value` is a valid articulation.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_articulation_validate(
    value: In<'_, FfiMidiArticulation>,
) -> StatusCode {
    match abi::required(value) {
        Ok(value) => resolve_articulation(*value).err().unwrap_or(StatusCode::Ok),
        Err(err) => report("value", err),
    }
}

use super::{AudioError, finite_range, invalid};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MidiEnvelope {
    pub attack_seconds: f32,
    /// Full-scale decay time; the sustain level determines where decay ends.
    pub decay_seconds: f32,
    pub sustain: f32,
    /// Full-scale release time; release starts at the envelope's current level.
    pub release_seconds: f32,
    pub velocity_attack_cents: f32,
    pub key_decay_cents: f32,
}

impl Default for MidiEnvelope {
    fn default() -> Self {
        Self {
            attack_seconds: 0.0,
            decay_seconds: 0.0,
            sustain: 1.0,
            release_seconds: 0.0,
            velocity_attack_cents: 0.0,
            key_decay_cents: 0.0,
        }
    }
}

impl MidiEnvelope {
    test_access! {
        fn validate(self) -> Result<(), AudioError> {
            if !finite_range(self.attack_seconds, 0.0, 600.0)
                || !finite_range(self.decay_seconds, 0.0, 600.0)
                || !finite_range(self.sustain, 0.0, 1.0)
                || !finite_range(self.release_seconds, 0.0, 600.0)
                || !finite_range(self.velocity_attack_cents, -32_768.0, 32_768.0)
                || !finite_range(self.key_decay_cents, -32_768.0, 32_768.0)
            {
                return Err(invalid("invalid envelope time, sustain or scaling"));
            }
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MidiArticulation {
    pub amplitude: MidiEnvelope,
    pub pitch: MidiEnvelope,
    pub pitch_envelope_cents: f32,
    pub key_tracking: bool,
    pub pan: f32,
    pub lfo_hz: f32,
    pub lfo_delay_seconds: f32,
    pub lfo_pitch_cents: f32,
    pub lfo_gain_db: f32,
    pub mod_wheel_pitch_cents: f32,
    pub mod_wheel_gain_db: f32,
}

impl Default for MidiArticulation {
    fn default() -> Self {
        Self {
            amplitude: MidiEnvelope::default(),
            pitch: MidiEnvelope::default(),
            pitch_envelope_cents: 0.0,
            key_tracking: true,
            pan: 0.0,
            lfo_hz: 5.0,
            lfo_delay_seconds: 0.01,
            lfo_pitch_cents: 0.0,
            lfo_gain_db: 0.0,
            mod_wheel_pitch_cents: 0.0,
            mod_wheel_gain_db: 0.0,
        }
    }
}

impl MidiArticulation {
    pub fn validate(self) -> Result<(), AudioError> {
        self.amplitude.validate()?;
        self.pitch.validate()?;
        if !finite_range(self.pan, -1.0, 1.0)
            || !finite_range(self.lfo_hz, 0.0, 100.0)
            || !finite_range(self.lfo_delay_seconds, 0.0, 600.0)
            || !finite_range(self.pitch_envelope_cents, -32_768.0, 32_768.0)
            || !finite_range(self.lfo_pitch_cents, -32_768.0, 32_768.0)
            || !finite_range(self.mod_wheel_pitch_cents, -32_768.0, 32_768.0)
            || !finite_range(self.lfo_gain_db, -144.0, 144.0)
            || !finite_range(self.mod_wheel_gain_db, -144.0, 144.0)
        {
            return Err(invalid("invalid articulation pitch, pan or LFO controls"));
        }
        Ok(())
    }
}

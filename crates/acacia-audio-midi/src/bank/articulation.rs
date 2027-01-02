use super::{AudioError, finite_range, invalid};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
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

impl MidiEnvelope {
    /// Replaces [`Self::attack_seconds`].
    pub fn with_attack_seconds(mut self, attack_seconds: f32) -> Self {
        self.attack_seconds = attack_seconds;
        self
    }

    /// Replaces [`Self::decay_seconds`].
    pub fn with_decay_seconds(mut self, decay_seconds: f32) -> Self {
        self.decay_seconds = decay_seconds;
        self
    }

    /// Replaces [`Self::sustain`].
    pub fn with_sustain(mut self, sustain: f32) -> Self {
        self.sustain = sustain;
        self
    }

    /// Replaces [`Self::release_seconds`].
    pub fn with_release_seconds(mut self, release_seconds: f32) -> Self {
        self.release_seconds = release_seconds;
        self
    }

    /// Replaces [`Self::velocity_attack_cents`].
    pub fn with_velocity_attack_cents(mut self, velocity_attack_cents: f32) -> Self {
        self.velocity_attack_cents = velocity_attack_cents;
        self
    }

    /// Replaces [`Self::key_decay_cents`].
    pub fn with_key_decay_cents(mut self, key_decay_cents: f32) -> Self {
        self.key_decay_cents = key_decay_cents;
        self
    }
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

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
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

impl MidiArticulation {
    /// Replaces [`Self::amplitude`].
    pub fn with_amplitude(mut self, amplitude: MidiEnvelope) -> Self {
        self.amplitude = amplitude;
        self
    }

    /// Replaces [`Self::pitch`].
    pub fn with_pitch(mut self, pitch: MidiEnvelope) -> Self {
        self.pitch = pitch;
        self
    }

    /// Replaces [`Self::pitch_envelope_cents`].
    pub fn with_pitch_envelope_cents(mut self, pitch_envelope_cents: f32) -> Self {
        self.pitch_envelope_cents = pitch_envelope_cents;
        self
    }

    /// Replaces [`Self::key_tracking`].
    pub fn with_key_tracking(mut self, key_tracking: bool) -> Self {
        self.key_tracking = key_tracking;
        self
    }

    /// Replaces [`Self::pan`].
    pub fn with_pan(mut self, pan: f32) -> Self {
        self.pan = pan;
        self
    }

    /// Replaces [`Self::lfo_hz`].
    pub fn with_lfo_hz(mut self, lfo_hz: f32) -> Self {
        self.lfo_hz = lfo_hz;
        self
    }

    /// Replaces [`Self::lfo_delay_seconds`].
    pub fn with_lfo_delay_seconds(mut self, lfo_delay_seconds: f32) -> Self {
        self.lfo_delay_seconds = lfo_delay_seconds;
        self
    }

    /// Replaces [`Self::lfo_pitch_cents`].
    pub fn with_lfo_pitch_cents(mut self, lfo_pitch_cents: f32) -> Self {
        self.lfo_pitch_cents = lfo_pitch_cents;
        self
    }

    /// Replaces [`Self::lfo_gain_db`].
    pub fn with_lfo_gain_db(mut self, lfo_gain_db: f32) -> Self {
        self.lfo_gain_db = lfo_gain_db;
        self
    }

    /// Replaces [`Self::mod_wheel_pitch_cents`].
    pub fn with_mod_wheel_pitch_cents(mut self, mod_wheel_pitch_cents: f32) -> Self {
        self.mod_wheel_pitch_cents = mod_wheel_pitch_cents;
        self
    }

    /// Replaces [`Self::mod_wheel_gain_db`].
    pub fn with_mod_wheel_gain_db(mut self, mod_wheel_gain_db: f32) -> Self {
        self.mod_wheel_gain_db = mod_wheel_gain_db;
        self
    }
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

use crate::voice::modulation::control::ModulatorActionInternal;
use acacia_audio_effects::AudioEffectParameterIdInternal as _;

use serde::{Deserialize, Serialize};

pub mod block;
#[cfg(feature = "test-support")]
pub mod combination;
#[cfg(not(feature = "test-support"))]
mod combination;
pub mod control;
#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;
pub use combination::evaluate;
pub use combination::{AudioModulationCombination, ModulationCombinationInternal};
pub use control::{AudioModulation, AudioModulatorOwner, ModulatorAction};
pub use state::RecordedModulator;

pub const MAX_MODULATORS: usize = 8;

/// The shape of one LFO cycle, from `min` to `max` and back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioLfoWaveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// What a modulator moves. Effect parameters and transposition scale the
/// signal by `amount` before combining it with the underlying value. Other
/// targets use the signal directly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioModulationTarget {
    Volume,
    PlaybackRate,
    /// Binds the current matching effect, or the first matching installation.
    /// Removing or replacing that effect retires this modulator and its handle.
    /// Moving, bypassing or reloading its impulse response preserves the binding.
    /// A different effect or empty slot leaves an unbound modulator running.
    EffectParameter {
        slot: usize,
        parameter: acacia_audio_effects::AudioEffectParameterId,
        amount: f32,
    },
    /// Multiply the base level of an existing route. The phase continues
    /// while the route is absent or solo-muted; adding it later uses the
    /// current phase.
    SendLevel {
        bus: acacia_audio_core::AudioBusId,
        tap: acacia_audio_clock::AudioSendTap,
    },
    /// Stereo pan or spatial balance, clamped to -1..1 after all slots.
    /// The phase advances on mono and multichannel output too.
    Pan,
    /// Independent transposition in semitones: scales the signal by `amount`,
    /// then combines after clock automation and clamps to -24..24. Requires a
    /// clip or PCM stream and retains the processor's analysis window/lookahead.
    Transposition {
        amount: f32,
    },
}

/// A sample-rate control signal and the value it moves. Installing a slot
/// restarts its phase.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum AudioModulator {
    Lfo {
        waveform: AudioLfoWaveform,
        frequency_hz: f32,
        min: f32,
        max: f32,
        /// Initial phase in cycles, from zero (inclusive) to one (exclusive).
        phase: f32,
        target: AudioModulationTarget,
        combination: AudioModulationCombination,
    },
    /// Linear attack, hold, decay, sustain and release. Key-off begins release
    /// from the current level. A completed envelope stays at zero; it does not
    /// stop source or effect processing.
    Ahdsr {
        attack_seconds: f32,
        hold_seconds: f32,
        decay_seconds: f32,
        sustain: f32,
        release_seconds: f32,
        target: AudioModulationTarget,
        combination: AudioModulationCombination,
    },
    /// Seeded sample-and-hold. Rate zero chooses one value for the slot's lifetime.
    Random {
        min: f32,
        max: f32,
        rate_hz: f32,
        seed: u64,
        target: AudioModulationTarget,
        combination: AudioModulationCombination,
    },
    /// Post-fader bus level, delayed by one fixed render block. Floor/ceiling
    /// map decibels to the output range; attack/release are seconds.
    /// Inversion maps louder keys toward `min`. Missing keys behave as silence.
    Sidechain {
        key_bus: acacia_audio_core::AudioBusId,
        floor_db: f32,
        ceiling_db: f32,
        attack_seconds: f32,
        release_seconds: f32,
        min: f32,
        max: f32,
        inverted: bool,
        target: AudioModulationTarget,
        combination: AudioModulationCombination,
    },
}

impl AudioModulator {
    /// The value this modulator moves.
    pub fn target(&self) -> AudioModulationTarget {
        match *self {
            Self::Lfo { target, .. }
            | Self::Ahdsr { target, .. }
            | Self::Random { target, .. }
            | Self::Sidechain { target, .. } => target,
        }
    }

    /// How the signal combines with the value it moves.
    pub fn combination(&self) -> AudioModulationCombination {
        match *self {
            Self::Lfo { combination, .. }
            | Self::Ahdsr { combination, .. }
            | Self::Random { combination, .. }
            | Self::Sidechain { combination, .. } => combination,
        }
    }

    /// This signal, moving `value` instead.
    pub fn with_target(mut self, value: AudioModulationTarget) -> Self {
        match &mut self {
            Self::Lfo { target, .. }
            | Self::Ahdsr { target, .. }
            | Self::Random { target, .. }
            | Self::Sidechain { target, .. } => *target = value,
        }
        self
    }

    /// This signal, combining with its target by `value` instead.
    pub fn with_combination(mut self, value: AudioModulationCombination) -> Self {
        match &mut self {
            Self::Lfo { combination, .. }
            | Self::Ahdsr { combination, .. }
            | Self::Random { combination, .. }
            | Self::Sidechain { combination, .. } => *combination = value,
        }
        self
    }
}

/// Whether the signal's own settings are in range, whatever it moves.
fn validate_signal(modulator: &AudioModulator) -> Result<(), acacia_audio_core::AudioError> {
    let range = |min: f32, max: f32| min.is_finite() && max.is_finite() && -16.0 <= min && min <= max && max <= 16.0;
    let rate = |value: f32| value.is_finite() && (0.0..=1000.0).contains(&value);
    let valid = match *modulator {
        AudioModulator::Sidechain {
            attack_seconds: attack,
            release_seconds: release,
            floor_db,
            ceiling_db,
            min,
            max,
            ..
        } => {
            range(min, max)
                && [attack, release]
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=86400.0).contains(v))
                && floor_db.is_finite()
                && ceiling_db.is_finite()
                && -120.0 <= floor_db
                && floor_db < ceiling_db
                && ceiling_db <= 24.0
        }
        AudioModulator::Lfo {
            frequency_hz,
            phase,
            min,
            max,
            ..
        } => range(min, max) && rate(frequency_hz) && frequency_hz > 0.0 && (0.0..1.0).contains(&phase),
        AudioModulator::Ahdsr {
            attack_seconds: attack,
            hold_seconds: hold,
            decay_seconds: decay,
            sustain,
            release_seconds: release,
            ..
        } => {
            [attack, hold, decay, release]
                .iter()
                .all(|v| v.is_finite() && (0.0..=86400.0).contains(v))
                && (0.0..=1.0).contains(&sustain)
        }
        AudioModulator::Random { min, max, rate_hz, .. } => range(min, max) && rate(rate_hz),
    };
    if valid {
        Ok(())
    } else {
        Err(acacia_audio_core::AudioError::InvalidParameter {
            name: "modulator",
            reason: "invalid modulation bounds, frequency, phase or envelope duration/level",
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ModulatorState {
    sidechain: super::sidechain::SidechainEnvelope,
    definition: AudioModulator,
    seconds: f64,
    phase: f64,
    random_state: u64,
    random_value: f32,
    release: Option<(f64, f32)>,
}

impl ModulatorState {
    pub fn control(&mut self, action: ModulatorAction) {
        if action.validate(self.definition).is_err() {
            return;
        }
        match action {
            ModulatorAction::Restart { release } => {
                *self = Self::new(self.definition);
                if release {
                    self.key_off();
                }
            }
            ModulatorAction::Release => self.key_off(),
        }
    }

    pub fn new(definition: AudioModulator) -> Self {
        let phase = match definition {
            AudioModulator::Lfo { phase, .. } => f64::from(phase),
            _ => 0.0,
        };
        let mut random_state = match definition {
            AudioModulator::Random { seed, .. } => seed,
            _ => 0,
        };
        let random_value = random(&mut random_state);
        Self {
            sidechain: Default::default(),
            definition,
            seconds: 0.0,
            phase,
            random_state,
            random_value,
            release: None,
        }
    }

    pub fn bounds(&self) -> (f32, f32) {
        self.definition.bounds()
    }

    pub fn sidechain_bus(&self) -> Option<acacia_audio_core::AudioBusId> {
        match self.definition {
            AudioModulator::Sidechain { key_bus, .. } => Some(key_bus),
            _ => None,
        }
    }
    pub fn target(&self) -> AudioModulationTarget {
        self.definition.target()
    }

    pub fn combination(&self) -> AudioModulationCombination {
        self.definition.combination()
    }
    pub fn key_off(&mut self) {
        if self.release.is_none() && matches!(self.definition, AudioModulator::Ahdsr { .. }) {
            self.release = Some((self.seconds, self.value()));
        }
    }

    fn value(&self) -> f32 {
        match self.definition {
            AudioModulator::Sidechain {
                floor_db,
                ceiling_db,
                min,
                max,
                inverted,
                ..
            } => {
                let level = 20.0 * self.sidechain.level.max(1e-10).log10();
                let value = ((level - floor_db) / (ceiling_db - floor_db)).clamp(0.0, 1.0);
                min + (max - min) * if inverted { 1.0 - value } else { value }
            }
            AudioModulator::Lfo { waveform, min, max, .. } => {
                let value = match waveform {
                    AudioLfoWaveform::Sine => 0.5 - 0.5 * (self.phase * std::f64::consts::TAU).cos(),
                    AudioLfoWaveform::Triangle => 1.0 - (2.0 * self.phase - 1.0).abs(),
                    AudioLfoWaveform::Saw => self.phase,
                    AudioLfoWaveform::Square => {
                        if self.phase < 0.5 {
                            0.0
                        } else {
                            1.0
                        }
                    }
                };
                min + (max - min) * value as f32
            }
            AudioModulator::Random { min, max, .. } => min + (max - min) * self.random_value,
            AudioModulator::Ahdsr {
                attack_seconds: attack,
                hold_seconds: hold,
                decay_seconds: decay,
                sustain,
                release_seconds: release,
                ..
            } => {
                if let Some((start, level)) = self.release {
                    return if release == 0.0 {
                        0.0
                    } else {
                        level * (1.0 - (self.seconds - start) / f64::from(release)).clamp(0.0, 1.0) as f32
                    };
                }
                let attack = f64::from(attack);
                let hold = f64::from(hold);
                let decay = f64::from(decay);
                if self.seconds < attack {
                    (self.seconds / attack) as f32
                } else if self.seconds < attack + hold {
                    1.0
                } else if self.seconds < attack + hold + decay {
                    1.0 + (sustain - 1.0) * ((self.seconds - attack - hold) / decay) as f32
                } else {
                    sustain
                }
            }
        }
    }
    pub fn next(&mut self, sample_rate: u32, input: f32) -> f32 {
        if let AudioModulator::Sidechain {
            attack_seconds: attack,
            release_seconds: release,
            ..
        } = self.definition
        {
            self.sidechain.advance(input, sample_rate, attack, release);
        }
        let value = self.value();
        let seconds = 1.0 / f64::from(sample_rate.max(1));
        self.seconds += seconds;
        let frequency = match self.definition {
            AudioModulator::Lfo { frequency_hz, .. } => frequency_hz,
            AudioModulator::Random { rate_hz, .. } => rate_hz,
            AudioModulator::Ahdsr { .. } | AudioModulator::Sidechain { .. } => 0.0,
        };
        self.phase += f64::from(frequency) * seconds;
        // Roundoff from repeated phase increments must not delay an exact
        // cycle boundary by one output sample (for example 7 Hz at 48 kHz).
        if self.phase >= 1.0 - 1e-12 {
            // Jump over unused random values in constant time even for unusually
            // low output rates. The generator state advances once per cycle.
            let cycles = (self.phase + 1e-12).floor() as u64;
            self.phase = (self.phase - cycles as f64).max(0.0);
            self.random_state = self
                .random_state
                .wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(cycles - 1));
            self.random_value = random(&mut self.random_state);
        }
        value
    }
}

fn random(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 40) as f32 / 16777216.0
}

/// What the engine asks of a modulator beyond the script API.
pub trait ModulatorInternal: Sized {
    /// The range of the signal before it combines with its target.
    fn bounds(&self) -> (f32, f32);

    /// Whether the signal and its target are in range, and whether the
    /// combination keeps volume, playback rate and send multipliers
    /// non-negative.
    fn validate(&self) -> Result<(), acacia_audio_core::AudioError>;

    fn transposes(&self) -> bool;

    fn validate_bus(&self) -> Result<(), acacia_audio_core::AudioError>;

    fn validate_custom_target<'a>(
        &self,
        parameters: impl FnOnce(usize) -> Option<&'a [acacia_audio_effects::AudioEffectParameterInfo]>,
    ) -> Result<(), acacia_audio_core::AudioError>;
}

impl ModulatorInternal for AudioModulator {
    fn bounds(&self) -> (f32, f32) {
        match *self {
            Self::Lfo { min, max, .. } | Self::Random { min, max, .. } | Self::Sidechain { min, max, .. } => (min, max),
            Self::Ahdsr { .. } => (0.0, 1.0),
        }
    }

    fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        validate_signal(self)?;
        match self.target() {
            AudioModulationTarget::Pan => {}
            AudioModulationTarget::Transposition { amount } => {
                if !amount.is_finite() {
                    return Err(acacia_audio_core::AudioError::InvalidParameter {
                        name: "transposition modulator",
                        reason: "amount must be finite",
                    });
                }
            }
            AudioModulationTarget::EffectParameter {
                slot,
                parameter,
                amount,
            } => {
                let (effect, parameter) = (parameter.kind(), parameter.index());
                if slot >= acacia_audio_effects::MAX_EFFECTS
                    || !amount.is_finite()
                    || if effect == acacia_audio_effects::AudioEffectKind::Custom {
                        parameter >= acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS
                    } else {
                        acacia_audio_effects::engine::effect_params(effect)
                            .get(parameter)
                            .is_none()
                    }
                    || (effect == acacia_audio_effects::AudioEffectKind::Limiter
                        && parameter == acacia_audio_effects::effects::Limiter::LOOKAHEAD_MS)
                    || (effect == acacia_audio_effects::AudioEffectKind::MultibandDynamics
                        && parameter == acacia_audio_effects::effects::MultibandDynamics::LOOKAHEAD_MS)
                {
                    return Err(acacia_audio_core::AudioError::InvalidParameter {
                        name: "effect modulator",
                        reason: "requires slot 0..8, finite amount and a parameter the effect has; latency-changing lookahead is not modulatable",
                    });
                }
            }
            _ if self.combination() != AudioModulationCombination::Add && self.bounds().0 < 0.0 => {
                return Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "modulator",
                    reason: "volume, playback_rate and send replacement values or multipliers must be non-negative",
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn transposes(&self) -> bool {
        matches!(self.target(), AudioModulationTarget::Transposition { .. })
    }

    fn validate_bus(&self) -> Result<(), acacia_audio_core::AudioError> {
        self.validate()?;
        if matches!(
            self.target(),
            AudioModulationTarget::Volume
                | AudioModulationTarget::EffectParameter { .. }
                | AudioModulationTarget::SendLevel { .. }
        ) {
            Ok(())
        } else {
            Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "bus modulator",
                reason: "bus targets are volume, effect parameters and sends",
            })
        }
    }

    fn validate_custom_target<'a>(
        &self,
        parameters: impl FnOnce(usize) -> Option<&'a [acacia_audio_effects::AudioEffectParameterInfo]>,
    ) -> Result<(), acacia_audio_core::AudioError> {
        if let AudioModulationTarget::EffectParameter { slot, parameter, .. } = self.target()
            && parameter.kind() == acacia_audio_effects::AudioEffectKind::Custom
            && parameters(slot)
                .and_then(|parameters| parameters.get(parameter.index()))
                .and_then(acacia_audio_effects::engine::float_bounds)
                .is_none()
        {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "custom effect modulator",
                reason: "requires a float parameter on an installed custom effect",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/voice/modulation.rs"]
mod tests;

use crate::voice::modulation::control::ModulatorActionInternal;

use serde::{Deserialize, Serialize};

#[cfg(feature = "test-support")]
pub mod block;
#[cfg(not(feature = "test-support"))]
pub(crate) mod block;
#[cfg(feature = "test-support")]
pub mod combination;
#[cfg(not(feature = "test-support"))]
mod combination;
pub mod control;
#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;
pub use combination::ModulationCombination;
pub(crate) use combination::evaluate;
pub use control::{ModulatorAction, ModulatorHandle, ModulatorOwner};
pub use state::RecordedModulator;

pub const MAX_MODULATORS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum LfoWaveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// Effect parameters and transposition scale the source by `amount` before
/// combining it with the underlying value. Other targets use the source directly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum ModulationTarget {
    Volume,
    PlaybackRate,
    /// Binds the current matching effect, or the first matching installation.
    /// Removing or replacing that effect retires this modulator and its handle.
    /// Moving, bypassing or reloading its impulse response preserves the binding.
    /// A different kind or empty slot leaves an unbound modulator running.
    EffectParameter {
        slot: usize,
        kind: acacia_audio_effects::DspEffectKind,
        index: usize,
        amount: f32,
    },
    /// Multiply an existing route's base level. The phase continues while the
    /// route is absent or solo-muted; adding it later uses the current phase.
    SendLevel {
        bus: acacia_audio_core::BusId,
        tap: acacia_audio_clock::SendTap,
    },
    /// Stereo pan or spatial balance, clamped to -1..1 after all slots.
    /// The phase advances on mono and multichannel output too.
    Pan,
    /// Independent transposition in semitones: scales the source by `amount`,
    /// then combines after clock automation and clamps to -24..24. Requires a
    /// clip or PCM stream and retains the processor's analysis window/lookahead.
    Transposition {
        amount: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Modulator {
    pub target: ModulationTarget,
    pub source: ModulatorSource,
    pub combination: ModulationCombination,
}

impl Modulator {
    pub fn volume(source: ModulatorSource) -> Self {
        Self {
            target: ModulationTarget::Volume,
            source,
            combination: ModulationCombination::Multiply,
        }
    }

    pub fn playback_rate(source: ModulatorSource) -> Self {
        Self {
            target: ModulationTarget::PlaybackRate,
            source,
            combination: ModulationCombination::Multiply,
        }
    }

    pub fn pan(source: ModulatorSource) -> Self {
        Self {
            target: ModulationTarget::Pan,
            source,
            combination: ModulationCombination::Add,
        }
    }

    pub fn transposition(amount: f32, source: ModulatorSource) -> Self {
        Self {
            target: ModulationTarget::Transposition { amount },
            source,
            combination: ModulationCombination::Add,
        }
    }

    pub fn send(
        bus: acacia_audio_core::BusId,
        tap: acacia_audio_clock::SendTap,
        source: ModulatorSource,
    ) -> Self {
        Self {
            target: ModulationTarget::SendLevel { bus, tap },
            source,
            combination: ModulationCombination::Multiply,
        }
    }

    pub fn effect_parameter(
        slot: usize,
        kind: acacia_audio_effects::DspEffectKind,
        index: usize,
        amount: f32,
        source: ModulatorSource,
    ) -> Self {
        Self {
            target: ModulationTarget::EffectParameter {
                slot,
                kind,
                index,
                amount,
            },
            source,
            combination: ModulationCombination::Add,
        }
    }

    pub fn with_combination(mut self, combination: ModulationCombination) -> Self {
        self.combination = combination;
        self
    }

    pub fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        self.source.validate()?;
        match self.target {
            ModulationTarget::Pan => {}
            ModulationTarget::Transposition { amount } => {
                if !amount.is_finite() {
                    return Err(acacia_audio_core::AudioError::InvalidParameter {
                        name: "transposition modulator",
                        reason: "amount must be finite",
                    });
                }
            }
            ModulationTarget::EffectParameter {
                slot,
                kind,
                index,
                amount,
            } => {
                if slot >= crate::dsp::chain::MAX_EFFECTS
                    || !amount.is_finite()
                    || if kind == acacia_audio_effects::DspEffectKind::Custom {
                        index >= acacia_audio_effects::dsp::MAX_DSP_PARAMETERS
                    } else {
                        kind.params().get(index).is_none()
                    }
                    || (kind == acacia_audio_effects::DspEffectKind::Limiter
                        && index == acacia_audio_effects::dsp::Limiter::LOOKAHEAD_MS)
                    || (kind == acacia_audio_effects::DspEffectKind::MultibandDynamics
                        && index == acacia_audio_effects::dsp::MultibandDynamics::LOOKAHEAD_MS)
                {
                    return Err(acacia_audio_core::AudioError::InvalidParameter {
                        name: "effect modulator",
                        reason: "requires slot 0..8, finite amount and a valid parameter index; latency-changing lookahead is not modulatable",
                    });
                }
            }
            _ if self.combination != ModulationCombination::Add && self.source.bounds().0 < 0.0 => {
                return Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "modulator",
                    reason: "volume, playback_rate and send replacement values or multipliers must be non-negative",
                });
            }
            _ => {}
        }
        Ok(())
    }
}

/// A sample-rate control signal. Installing a slot restarts its phase.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModulatorSource {
    /// Post-fader bus level, delayed by one fixed render block. Attack/release
    /// are seconds; floor/ceiling map decibels to the output range. Inversion
    /// maps louder keys toward `min`. Missing keys behave as silence.
    Sidechain {
        key_bus: acacia_audio_core::BusId,
        attack: f32,
        release: f32,
        floor_db: f32,
        ceiling_db: f32,
        min: f32,
        max: f32,
        invert: bool,
    },
    Lfo {
        waveform: LfoWaveform,
        frequency_hz: f32,
        /// Initial phase in cycles, from zero (inclusive) to one (exclusive).
        phase: f32,
        min: f32,
        max: f32,
    },
    /// Linear attack, hold, decay, sustain and release. Key-off begins release
    /// from the current level. A completed envelope stays at zero; it does not
    /// stop source or effect processing.
    Ahdsr {
        attack: f32,
        hold: f32,
        decay: f32,
        sustain: f32,
        release: f32,
    },
    /// Seeded sample-and-hold. Rate zero chooses one value for the slot's lifetime.
    Random {
        min: f32,
        max: f32,
        rate_hz: f32,
        seed: u64,
    },
}

impl ModulatorSource {
    pub(crate) fn bounds(&self) -> (f32, f32) {
        match *self {
            Self::Lfo { min, max, .. }
            | Self::Random { min, max, .. }
            | Self::Sidechain { min, max, .. } => (min, max),
            Self::Ahdsr { .. } => (0.0, 1.0),
        }
    }
    pub fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        let range = |min: f32, max: f32| {
            min.is_finite() && max.is_finite() && -16.0 <= min && min <= max && max <= 16.0
        };
        let rate = |value: f32| value.is_finite() && (0.0..=1000.0).contains(&value);
        let valid = match *self {
            Self::Sidechain {
                attack,
                release,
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
            Self::Lfo {
                frequency_hz,
                phase,
                min,
                max,
                ..
            } => {
                range(min, max)
                    && rate(frequency_hz)
                    && frequency_hz > 0.0
                    && (0.0..1.0).contains(&phase)
            }
            Self::Ahdsr {
                attack,
                hold,
                decay,
                sustain,
                release,
            } => {
                [attack, hold, decay, release]
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=86400.0).contains(v))
                    && (0.0..=1.0).contains(&sustain)
            }
            Self::Random {
                min, max, rate_hz, ..
            } => range(min, max) && rate(rate_hz),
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
}
test_access! {

#[derive(Debug, Clone, Copy)]
pub(crate) struct ModulatorState {
    sidechain: super::sidechain::SidechainEnvelope,
    definition: Modulator,
    seconds: f64,
    phase: f64,
    random_state: u64,
    random_value: f32,
    release: Option<(f64, f32)>,
}
}

impl ModulatorState {
    test_access! {
        pub(crate) fn control(&mut self, action: ModulatorAction) {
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
    }

    test_access! {

        pub(crate) fn new(definition: Modulator) -> Self {
            let phase = match definition.source {
                ModulatorSource::Lfo { phase, .. } => f64::from(phase),
                _ => 0.0,
            };
            let mut random_state = match definition.source {
                ModulatorSource::Random { seed, .. } => seed,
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
    }

    pub(crate) fn bounds(&self) -> (f32, f32) {
        self.definition.source.bounds()
    }

    pub(crate) fn sidechain_bus(&self) -> Option<acacia_audio_core::BusId> {
        match self.definition.source {
            ModulatorSource::Sidechain { key_bus, .. } => Some(key_bus),
            _ => None,
        }
    }
    test_access! {

        pub(crate) fn target(&self) -> ModulationTarget {
            self.definition.target
        }
    }

    pub(crate) fn combination(&self) -> ModulationCombination {
        self.definition.combination
    }
    test_access! {

        pub(crate) fn key_off(&mut self) {
            if self.release.is_none() && matches!(self.definition.source, ModulatorSource::Ahdsr { .. })
            {
                self.release = Some((self.seconds, self.value()));
            }
        }
    }

    fn value(&self) -> f32 {
        match self.definition.source {
            ModulatorSource::Sidechain {
                floor_db,
                ceiling_db,
                min,
                max,
                invert,
                ..
            } => {
                let level = 20.0 * self.sidechain.level.max(1e-10).log10();
                let value = ((level - floor_db) / (ceiling_db - floor_db)).clamp(0.0, 1.0);
                min + (max - min) * if invert { 1.0 - value } else { value }
            }
            ModulatorSource::Lfo {
                waveform, min, max, ..
            } => {
                let value = match waveform {
                    LfoWaveform::Sine => 0.5 - 0.5 * (self.phase * std::f64::consts::TAU).cos(),
                    LfoWaveform::Triangle => 1.0 - (2.0 * self.phase - 1.0).abs(),
                    LfoWaveform::Saw => self.phase,
                    LfoWaveform::Square => {
                        if self.phase < 0.5 {
                            0.0
                        } else {
                            1.0
                        }
                    }
                };
                min + (max - min) * value as f32
            }
            ModulatorSource::Random { min, max, .. } => min + (max - min) * self.random_value,
            ModulatorSource::Ahdsr {
                attack,
                hold,
                decay,
                sustain,
                release,
            } => {
                if let Some((start, level)) = self.release {
                    return if release == 0.0 {
                        0.0
                    } else {
                        level
                            * (1.0 - (self.seconds - start) / f64::from(release)).clamp(0.0, 1.0)
                                as f32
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
    test_access! {

        pub(crate) fn next(&mut self, sample_rate: u32, input: f32) -> f32 {
            if let ModulatorSource::Sidechain {
                attack, release, ..
            } = self.definition.source
            {
                self.sidechain.advance(input, sample_rate, attack, release);
            }
            let value = self.value();
            let seconds = 1.0 / f64::from(sample_rate.max(1));
            self.seconds += seconds;
            let frequency = match self.definition.source {
                ModulatorSource::Lfo { frequency_hz, .. } => frequency_hz,
                ModulatorSource::Random { rate_hz, .. } => rate_hz,
                ModulatorSource::Ahdsr { .. } | ModulatorSource::Sidechain { .. } => 0.0,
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
}

fn random(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 40) as f32 / 16777216.0
}

pub trait ModulatorInternal: Sized {
    fn transposes(&self) -> bool;

    fn validate_bus(&self) -> Result<(), acacia_audio_core::AudioError>;

    fn validate_custom_target<'a>(
        &self,
        parameters: impl FnOnce(usize) -> Option<&'a [acacia_audio_effects::DspParam]>,
    ) -> Result<(), acacia_audio_core::AudioError>;
}

impl ModulatorInternal for Modulator {
    fn transposes(&self) -> bool {
        matches!(self.target, ModulationTarget::Transposition { .. })
    }

    fn validate_bus(&self) -> Result<(), acacia_audio_core::AudioError> {
        self.validate()?;
        if matches!(
            self.target,
            ModulationTarget::Volume
                | ModulationTarget::EffectParameter { .. }
                | ModulationTarget::SendLevel { .. }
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
        parameters: impl FnOnce(usize) -> Option<&'a [acacia_audio_effects::DspParam]>,
    ) -> Result<(), acacia_audio_core::AudioError> {
        if let ModulationTarget::EffectParameter {
            slot,
            kind: acacia_audio_effects::DspEffectKind::Custom,
            index,
            ..
        } = self.target
            && parameters(slot)
                .and_then(|parameters| parameters.get(index))
                .and_then(acacia_audio_effects::DspParam::float_bounds)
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

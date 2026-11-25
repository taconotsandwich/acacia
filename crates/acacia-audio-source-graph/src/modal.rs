//! A modal impact source: a bank of decaying sines that a trigger strikes.

use acacia_audio_core::memory::AudioMemoryInternal;
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::DspSnapshotError;

pub const MAX_MODAL_MODES: usize = 64;

/// Amplitude falls by 60 dB, a factor of one thousand, over a mode's `decay`.
const LN_1000: f64 = 6.907_755_278_982_137;
/// Modes above this share of the sample rate are muted rather than aliased.
const HIGHEST_MODE: f64 = 0.49;
/// -120 dB of amplitude, as power: the bank has finished below this.
const SILENT_POWER: f64 = 1e-12;
/// A mode this far under silence flushes alone, so a short mode ringing beside
/// a long one never reaches denormals.
const MODE_FLOOR_POWER: f64 = 1e-24;

/// One decaying sine: `frequency` in Hz, `decay` the seconds to fall 60 dB, and
/// `gain` the amplitude a full strike gives it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModalMode {
    pub frequency: f32,
    pub decay: f32,
    pub gain: f32,
}
test_access! {

const fn mode(ratio: f32, decay: f32, gain: f32) -> ModalMode {
    ModalMode {
        frequency: ratio,
        decay,
        gain,
    }
}
}

/// A preset's modes, with `frequency` a ratio of the fundamental. Each preset's
/// gains sum to one, so a single full strike stays within full scale.
const METAL: [ModalMode; 5] = [
    mode(1.0, 3.0, 0.45),
    mode(2.756, 2.2, 0.27),
    mode(5.404, 1.6, 0.15),
    mode(8.933, 1.1, 0.09),
    mode(13.344, 0.7, 0.04),
];
const WOOD: [ModalMode; 4] = [
    mode(1.0, 0.25, 0.55),
    mode(2.57, 0.12, 0.27),
    mode(4.2, 0.07, 0.12),
    mode(6.7, 0.04, 0.06),
];
const GLASS: [ModalMode; 5] = [
    mode(1.0, 1.5, 0.4),
    mode(2.32, 1.1, 0.25),
    mode(4.25, 0.8, 0.18),
    mode(6.63, 0.5, 0.11),
    mode(9.38, 0.3, 0.06),
];
const STONE: [ModalMode; 4] = [
    mode(1.0, 0.12, 0.45),
    mode(1.87, 0.08, 0.3),
    mode(3.13, 0.05, 0.17),
    mode(4.9, 0.03, 0.08),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModalMaterial {
    #[default]
    Metal,
    Wood,
    Glass,
    Stone,
}

impl ModalMaterial {
    test_access! {
        fn preset(self) -> &'static [ModalMode] {
            match self {
                Self::Metal => &METAL,
                Self::Wood => &WOOD,
                Self::Glass => &GLASS,
                Self::Stone => &STONE,
            }
        }
    }
}

/// Authored `modes` sound as written. Without any, `material` supplies them,
/// tuned to `fundamental_hz`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModalOptions {
    pub material: ModalMaterial,
    pub fundamental_hz: f32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<ModalMode>,
}

impl Default for ModalOptions {
    fn default() -> Self {
        Self {
            material: ModalMaterial::default(),
            fundamental_hz: 440.0,
            modes: Vec::new(),
        }
    }
}

impl ModalOptions {
    /// The field at fault and why, for the graph's own error.
    pub(super) fn problem(&self) -> Option<(&'static str, &'static str)> {
        if !self.fundamental_hz.is_finite() || self.fundamental_hz <= 0.0 {
            return Some((
                "fundamental_hz",
                "fundamental_hz must be finite and positive",
            ));
        }
        if self.modes.len() > MAX_MODAL_MODES {
            return Some(("modes", "a modal node holds at most 64 modes"));
        }
        for mode in &self.modes {
            if !mode.frequency.is_finite() || mode.frequency <= 0.0 {
                return Some(("modes", "a mode's frequency must be finite and positive"));
            }
            if !mode.decay.is_finite() || mode.decay <= 0.0 {
                return Some(("modes", "a mode's decay must be finite and positive"));
            }
            if !(0.0..=1.0).contains(&mode.gain) {
                return Some(("modes", "a mode's gain must be within 0..=1"));
            }
        }
        None
    }
    test_access! {

        fn count(&self) -> usize {
            if self.modes.is_empty() {
                self.material.preset().len()
            } else {
                self.modes.len()
            }
        }
    }

    test_access! {

        fn mode(&self, index: usize) -> ModalMode {
            if self.modes.is_empty() {
                let preset = self.material.preset()[index];
                ModalMode {
                    frequency: preset.frequency * self.fundamental_hz,
                    ..preset
                }
            } else {
                self.modes[index]
            }
        }
    }
}
test_access! {

/// A mode's phasor. Its imaginary part is the mode's sample.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ModeState {
#[cfg(feature="test-support")]
    pub re: f64,
#[cfg(not(feature="test-support"))]
    re: f64,
#[cfg(feature="test-support")]
    pub im: f64,
#[cfg(not(feature="test-support"))]
    im: f64,
}
}

#[derive(Debug, Clone, Copy, Default)]
struct Rotation {
    re: f64,
    im: f64,
}
test_access! {

/// Everything is sized here, so striking and rendering allocate nothing.
#[derive(Debug)]
pub(crate) struct Modal {
    modes: DspBuffer<ModalMode>,
    rotations: DspBuffer<Rotation>,
    states: DspBuffer<ModeState>,
    rate: f64,
    playback: f32,
    ringing: bool,
    _storage: MemoryReservation,
}
}

impl Modal {
    test_access! {
        pub(crate) fn new(
            options: &ModalOptions,
            rate: u32,
            memory: &AudioMemory,
        ) -> Result<Box<Self>, AudioError> {
            let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
            let count = options.count();
            let mut modal = Box::new(Self {
                modes: DspBuffer::try_from_fn(count, memory, |index| Ok(options.mode(index)))?,
                rotations: DspBuffer::filled(count, Rotation::default(), memory)?,
                states: DspBuffer::filled(count, ModeState::default(), memory)?,
                rate: f64::from(rate),
                playback: 1.0,
                ringing: false,
                _storage: storage,
            });
            modal.tune(1.0);
            Ok(modal)
        }
    }

    /// Playback rate moves the modes and their decay together, as it would a
    /// recording of the impact.
    fn tune(&mut self, playback: f32) {
        self.playback = playback;
        let scale = f64::from(playback) / self.rate;
        for (rotation, mode) in self.rotations.iter_mut().zip(self.modes.iter()) {
            let cycles = f64::from(mode.frequency) * scale;
            *rotation = if cycles < HIGHEST_MODE {
                let radius = (-LN_1000 * scale / f64::from(mode.decay)).exp();
                let (sin, cos) = (TAU * cycles).sin_cos();
                Rotation {
                    re: radius * cos,
                    im: radius * sin,
                }
            } else {
                Rotation::default()
            };
        }
    }
    test_access! {

        /// Adds energy to whatever still rings: a retrigger neither restarts nor
        /// damps a mode, so strikes sum exactly as their separate renders would.
        /// Each mode starts from zero, so a strike makes no click of its own.
        pub(crate) fn strike(&mut self, velocity: f32) {
            if !velocity.is_finite() || velocity <= 0.0 {
                return;
            }
            let velocity = f64::from(velocity.min(1.0));
            for (state, mode) in self.states.iter_mut().zip(self.modes.iter()) {
                state.re += f64::from(mode.gain) * velocity;
            }
            self.ringing = true;
        }
    }

    test_access! {

        /// One sample, and whether the bank just fell silent. That fires once per
        /// ring, however many strikes fed it.
        pub(crate) fn sample(&mut self, playback_rate: f32) -> (f32, bool) {
            if !self.ringing {
                return (0.0, false);
            }
            let playback = playback_rate.max(0.0);
            if playback != self.playback {
                self.tune(playback);
            }
            let (mut value, mut power) = (0.0, 0.0);
            for (state, rotation) in self.states.iter_mut().zip(self.rotations.iter()) {
                value += state.im;
                let next = ModeState {
                    re: state.re * rotation.re - state.im * rotation.im,
                    im: state.re * rotation.im + state.im * rotation.re,
                };
                let mode_power = next.re * next.re + next.im * next.im;
                if mode_power < MODE_FLOOR_POWER {
                    *state = ModeState::default();
                } else {
                    *state = next;
                    power += mode_power;
                }
            }
            let finished = power < SILENT_POWER;
            if finished {
                self.states.fill(ModeState::default());
                self.ringing = false;
            }
            (value as f32, finished)
        }
    }

    test_access! {

        pub(crate) fn states(&self) -> &[ModeState] {
            &self.states
        }
    }

    test_access! {

        pub(crate) fn ringing(&self) -> bool {
            self.ringing
        }
    }

    test_access! {

        pub(crate) fn restore(
            &mut self,
            states: &[ModeState],
            ringing: bool,
        ) -> Result<(), DspSnapshotError> {
            if states.len() != self.states.len()
                || states
                    .iter()
                    .any(|state| !state.re.is_finite() || !state.im.is_finite())
            {
                return Err(DspSnapshotError::InvalidState);
            }
            self.states.copy_from_slice(states);
            self.ringing = ringing;
            Ok(())
        }
    }
}

use super::modulation::ModulatorState;
use crate::voice::modulation::MAX_MODULATORS;
use acacia_audio_core::BusId;

#[derive(Debug, Default)]
pub struct SidechainInputs {
    levels: Vec<[f32; MAX_MODULATORS]>,
}

pub trait SidechainBus {
    fn id(&self) -> BusId;
    fn sidechain_level(&self, sample: u64) -> f32;
}

impl SidechainInputs {
    pub fn reserve(&mut self, frames: usize) {
        if self.levels.capacity() < frames {
            self.levels
                .reserve_exact(frames.saturating_sub(self.levels.len()));
        }
    }

    pub fn prepare<B: SidechainBus>(
        &mut self,
        modulators: &[Option<ModulatorState>; MAX_MODULATORS],
        buses: &[B],
        start: u64,
        frames: usize,
    ) {
        self.levels.clear();
        for (slot, modulator) in modulators.iter().enumerate() {
            let Some(key) = modulator.as_ref().and_then(ModulatorState::sidechain_bus) else {
                continue;
            };
            let Some(bus) = buses.iter().find(|bus| bus.id() == key) else {
                continue;
            };
            if self.levels.is_empty() {
                self.levels.resize(frames, [0.0; MAX_MODULATORS]);
            }
            for (frame, levels) in self.levels.iter_mut().enumerate() {
                levels[slot] = bus.sidechain_level(start.saturating_add(frame as u64));
            }
        }
    }

    pub fn level(&self, slot: usize, frame: usize) -> f32 {
        self.levels.get(frame).map_or(0.0, |levels| levels[slot])
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SidechainEnvelope {
    pub(crate) level: f32,
    rate: u32,
    attack: f32,
    release: f32,
}

impl SidechainEnvelope {
    test_access! {
        pub(super) fn snapshot(&self) -> (f32, u32, f32, f32) {
            (self.level, self.rate, self.attack, self.release)
        }
    }

    pub(super) fn restored(level: f32, rate: u32, attack: f32, release: f32) -> Self {
        Self {
            level,
            rate,
            attack,
            release,
        }
    }

    pub(crate) fn advance(&mut self, input: f32, rate: u32, attack: f32, release: f32) {
        if self.rate != rate {
            self.rate = rate;
            self.attack = acacia_audio_effects::dsp::smoothing_coefficient(attack * 1000.0, rate);
            self.release = acacia_audio_effects::dsp::smoothing_coefficient(release * 1000.0, rate);
        }
        let input = if input.is_finite() {
            input.max(0.0)
        } else {
            0.0
        };
        let coefficient = if input > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = input + coefficient * (self.level - input);
    }
}

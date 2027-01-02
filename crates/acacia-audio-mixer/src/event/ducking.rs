use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioDuckingMode {
    #[default]
    Age,
    Distance,
    Priority,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioConcurrencyDucking {
    /// Each lower-ranked member receives one additional factor of this gain.
    pub volume_scale: f32,
    pub mode: AudioDuckingMode,
    pub attack_seconds: f32,
    pub recovery_seconds: f32,
    pub can_recover: bool,
}

impl AudioConcurrencyDucking {
    /// Replaces [`Self::volume_scale`].
    pub fn with_volume_scale(mut self, volume_scale: f32) -> Self {
        self.volume_scale = volume_scale;
        self
    }

    /// Replaces [`Self::mode`].
    pub fn with_mode(mut self, mode: AudioDuckingMode) -> Self {
        self.mode = mode;
        self
    }

    /// Replaces [`Self::attack_seconds`].
    pub fn with_attack_seconds(mut self, attack_seconds: f32) -> Self {
        self.attack_seconds = attack_seconds;
        self
    }

    /// Replaces [`Self::recovery_seconds`].
    pub fn with_recovery_seconds(mut self, recovery_seconds: f32) -> Self {
        self.recovery_seconds = recovery_seconds;
        self
    }

    /// Replaces [`Self::can_recover`].
    pub fn with_can_recover(mut self, can_recover: bool) -> Self {
        self.can_recover = can_recover;
        self
    }
}

impl Default for AudioConcurrencyDucking {
    fn default() -> Self {
        Self {
            volume_scale: 1.0,
            mode: AudioDuckingMode::Age,
            attack_seconds: 0.0,
            recovery_seconds: 0.0,
            can_recover: true,
        }
    }
}

impl Validate for AudioConcurrencyDucking {
    fn validate(&self) -> Result<(), AudioError> {
        if !self.volume_scale.is_finite()
            || !(0.0..=1.0).contains(&self.volume_scale)
            || !self.attack_seconds.is_finite()
            || self.attack_seconds < 0.0
            || !self.recovery_seconds.is_finite()
            || self.recovery_seconds < 0.0
        {
            return Err(super::concurrency::refused(
                "ducking needs gain in 0..1 and finite non-negative fade times",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct DuckEnvelope {
    from: f32,
    pub target: f32,
    start: u64,
    end: u64,
}

impl Default for DuckEnvelope {
    fn default() -> Self {
        Self {
            from: 1.0,
            target: 1.0,
            start: 0,
            end: 0,
        }
    }
}

impl DuckEnvelope {
    fn current(self, sample: u64) -> f32 {
        if sample >= self.end || self.end == self.start {
            return self.target;
        }
        let elapsed = sample.saturating_sub(self.start) as f64;
        self.from + (self.target - self.from) * (elapsed / (self.end - self.start) as f64) as f32
    }

    fn set(&mut self, target: f32, seconds: f32, sample: u64, rate: u32) {
        if self.target == target {
            return;
        }
        *self = Self {
            from: self.current(sample),
            target,
            start: sample,
            end: sample.saturating_add((f64::from(seconds) * f64::from(rate)).ceil() as u64),
        };
    }

    pub fn combine(self, other: Self, sample: u64) -> Self {
        Self {
            from: self.current(sample) * other.current(sample),
            target: self.target * other.target,
            start: sample,
            end: self.end.max(other.end).max(sample),
        }
    }

    pub fn snapshot(self, sample: u64, rate: u32) -> crate::command::DuckingRamp {
        crate::command::DuckingRamp {
            initial: self.current(sample),
            target: self.target,
            fade: AudioFade::linear(self.end.saturating_sub(sample) as f32 / rate as f32),
            dsp_sample: sample,
        }
    }
}

#[derive(Default)]
pub struct DuckingState {
    groups: [Option<(u64, f32)>; 8],
    pub envelope: DuckEnvelope,
}

pub type DuckGains = [Option<(u64, f32, AudioConcurrencyDucking)>; 8];
impl DuckingState {
    pub fn update(&mut self, groups: DuckGains, sample: u64, rate: u32) {
        let mut target = 1.0;
        let mut seconds = 0.0_f32;
        let mut next = [None; 8];
        for (index, (id, gain, settings)) in groups.into_iter().flatten().enumerate() {
            let previous = self
                .groups
                .iter()
                .flatten()
                .find_map(|(group, gain)| (*group == id).then_some(*gain))
                .unwrap_or(1.0);
            let gain = if settings.can_recover { gain } else { gain.min(previous) };
            if gain != previous {
                seconds = seconds.max(if gain < previous {
                    settings.attack_seconds
                } else {
                    settings.recovery_seconds
                });
            }
            next[index] = Some((id, gain));
            target *= gain;
        }
        self.groups = next;
        self.envelope.set(target, seconds, sample, rate);
    }
}

#[cfg(test)]
#[path = "../tests/event/ducking.rs"]
mod tests;

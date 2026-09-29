use super::concurrency::{Concurrency, ConcurrencyPlayback};
use super::{AudioEvents, EventInstance};
use crate::{AudioError, Fade};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum DuckingMode {
    #[default]
    Age,
    Distance,
    Priority,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConcurrencyDucking {
    /// Each lower-ranked member receives one additional factor of this gain.
    pub volume_scale: f32,
    pub mode: DuckingMode,
    pub attack_seconds: f32,
    pub recovery_seconds: f32,
    pub can_recover: bool,
}

impl Default for ConcurrencyDucking {
    fn default() -> Self {
        Self {
            volume_scale: 1.0,
            mode: DuckingMode::Age,
            attack_seconds: 0.0,
            recovery_seconds: 0.0,
            can_recover: true,
        }
    }
}

impl ConcurrencyDucking {
    pub fn validate(self) -> Result<(), AudioError> {
        if !self.volume_scale.is_finite()
            || !(0.0..=1.0).contains(&self.volume_scale)
            || !self.attack_seconds.is_finite()
            || self.attack_seconds < 0.0
            || !self.recovery_seconds.is_finite()
            || self.recovery_seconds < 0.0
        {
            return Err(AudioError::InvalidEvent(
                "ducking needs gain in 0..1 and finite non-negative fade times".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DuckEnvelope {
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
            fade: Fade::linear(self.end.saturating_sub(sample) as f32 / rate as f32),
            dsp_sample: sample,
        }
    }
}

#[derive(Default)]
pub(crate) struct DuckingState {
    groups: HashMap<String, f32>,
    pub envelope: DuckEnvelope,
}

impl EventInstance {
    pub(super) fn ducking_envelope(&self, sample: u64) -> DuckEnvelope {
        self.ducking
            .envelope
            .combine(self.inherited.ducking, sample)
    }
}

impl AudioEvents {
    pub(super) fn refresh_ducking(&mut self, sample: u64, rate: u32) {
        self.refresh_concurrency_members();
        let concurrency = self.concurrency.lock();
        let gains = concurrency.ducking_gains();
        for (id, groups) in gains {
            let ConcurrencyPlayback::Event(id) = id else {
                continue;
            };
            let Some(instance) = self.instances.get_mut(&id) else {
                continue;
            };
            instance.ducking.update(groups, sample, rate);
        }
    }
}

impl Concurrency {
    pub fn ducking_gains(
        &self,
    ) -> BTreeMap<ConcurrencyPlayback, Vec<(&str, f32, ConcurrencyDucking)>> {
        let mut gains: BTreeMap<ConcurrencyPlayback, Vec<(&str, f32, ConcurrencyDucking)>> =
            BTreeMap::new();
        for (name, settings) in &self.settings {
            let mut owners: BTreeMap<u64, Vec<_>> = BTreeMap::new();
            for (id, member) in &self.members {
                if member.groups().contains(name) {
                    owners
                        .entry(if settings.limit_to_owner {
                            member.owner
                        } else {
                            0
                        })
                        .or_default()
                        .push((*id, member));
                }
            }
            for members in owners.values_mut() {
                members.sort_by(|(a_id, a), (b_id, b)| {
                    let rank = match settings.ducking.mode {
                        DuckingMode::Age => std::cmp::Ordering::Equal,
                        DuckingMode::Distance => a.distance.total_cmp(&b.distance),
                        DuckingMode::Priority => b.priority.cmp(&a.priority),
                    };
                    rank.then_with(|| b.order.cmp(&a.order))
                        .then_with(|| a_id.cmp(b_id))
                });
                for (rank, (id, _)) in members.iter().enumerate() {
                    gains.entry(*id).or_default().push((
                        name,
                        settings.ducking.volume_scale.powi(rank as i32),
                        settings.ducking,
                    ));
                }
            }
        }
        gains
    }
}

impl DuckingState {
    pub fn update(&mut self, groups: Vec<(&str, f32, ConcurrencyDucking)>, sample: u64, rate: u32) {
        let mut target = 1.0;
        let mut seconds = 0.0_f32;
        for (name, gain, settings) in groups {
            let previous = self.groups.entry(name.into()).or_insert(1.0);
            let gain = if settings.can_recover {
                gain
            } else {
                gain.min(*previous)
            };
            if gain != *previous {
                seconds = seconds.max(if gain < *previous {
                    settings.attack_seconds
                } else {
                    settings.recovery_seconds
                });
            }
            *previous = gain;
            target *= gain;
        }
        self.envelope.set(target, seconds, sample, rate);
    }
}

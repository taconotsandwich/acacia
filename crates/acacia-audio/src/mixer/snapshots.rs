use super::snapshot_ramp::SnapshotRamp;
use crate::event::{ActiveSnapshot, BlendedMix, SnapshotData, blend};
use crate::{AudioError, Fade, FadeShape};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

struct SnapshotActivation {
    data: Arc<SnapshotData>,
    manual: bool,
    owners: BTreeSet<crate::AudioEventId>,
    from: f32,
    target: f32,
    started: u64,
    duration: u64,
    order: u64,
    shape: FadeShape,
}

impl SnapshotActivation {
    fn weight(&self, sample: u64) -> f32 {
        if sample < self.started {
            return self.from;
        }
        let weight = if self.duration == 0 {
            1.0
        } else {
            (sample.saturating_sub(self.started) as f64 / self.duration as f64).min(1.0) as f32
        };
        self.from + (self.target - self.from) * self.shape.sample(weight)
    }
}

#[derive(Default)]
pub(super) struct Snapshots {
    definitions: BTreeMap<String, Arc<SnapshotData>>,
    active: BTreeMap<String, SnapshotActivation>,
    next_order: u64,
    pub applied_volumes: BTreeMap<u32, SnapshotRamp>,
    pub applied_effects: BTreeMap<(u32, usize, usize), f32>,
}

impl Snapshots {
    pub fn register(&mut self, data: &SnapshotData) {
        self.definitions
            .insert(data.name.clone(), Arc::new(data.clone()));
    }

    pub fn definition(&self, name: &str) -> Option<&SnapshotData> {
        self.definitions.get(name).map(AsRef::as_ref)
    }

    pub fn is_active(&self, name: &str, sample: u64) -> bool {
        self.active
            .get(name)
            .is_some_and(|active| active.target != 0.0 || active.weight(sample) > 0.0)
    }

    pub fn activate(
        &mut self,
        name: &str,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let data = self
            .definitions
            .get(name)
            .cloned()
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown snapshot '{name}'")))?;
        self.activate_data(data, None, sample, rate, fade)
    }

    pub fn acquire(
        &mut self,
        data: Arc<SnapshotData>,
        owner: crate::AudioEventId,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.activate_data(data, Some(owner), sample, rate, fade)
    }

    fn activate_data(
        &mut self,
        data: Arc<SnapshotData>,
        owner: Option<crate::AudioEventId>,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        if let Some(active) = self.active.get_mut(&data.name) {
            if !active.owners.is_empty() && active.data != data {
                return Err(AudioError::InvalidEvent(
                    "active snapshot owners use a different definition".into(),
                ));
            }
            if let Some(owner) = owner.filter(|_| active.target != 0.0) {
                if active.data != data {
                    return Err(AudioError::InvalidEvent(
                        "snapshot definition differs from the active mix".into(),
                    ));
                }
                active.owners.insert(owner);
                return Ok(());
            }
        }
        self.next_order = self.next_order.saturating_add(1);
        let from = self
            .active
            .get(&data.name)
            .map_or(0.0, |active| active.weight(sample));
        let previous = self.active.remove(&data.name);
        let mut owners = previous
            .as_ref()
            .map_or_else(BTreeSet::new, |active| active.owners.clone());
        if let Some(owner) = owner {
            owners.insert(owner);
        }
        let manual = owner.is_none() || previous.is_some_and(|active| active.manual);
        self.active.insert(
            data.name.clone(),
            SnapshotActivation {
                data,
                manual,
                owners,
                from,
                target: 1.0,
                started: sample,
                duration: (f64::from(fade.seconds) * f64::from(rate)).round() as u64,
                order: self.next_order,
                shape: fade.shape,
            },
        );
        Ok(())
    }

    pub fn deactivate(
        &mut self,
        name: &str,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let active = self
            .active
            .get_mut(name)
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown active snapshot '{name}'")))?;
        active.manual = false;
        if !active.owners.is_empty() {
            return Ok(());
        }
        Self::fade_out(active, sample, rate, fade);
        Ok(())
    }

    pub fn release(
        &mut self,
        name: &str,
        owner: crate::AudioEventId,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        let active = self
            .active
            .get_mut(name)
            .ok_or_else(|| AudioError::InvalidEvent("snapshot owner is missing".into()))?;
        if !active.owners.remove(&owner) {
            return Err(AudioError::InvalidEvent("snapshot owner is missing".into()));
        }
        if active.manual || !active.owners.is_empty() {
            return Ok(sample);
        }
        Self::fade_out(active, sample, rate, fade);
        Ok(if active.from == 0.0 {
            sample
        } else {
            sample.saturating_add(active.duration)
        })
    }

    fn fade_out(active: &mut SnapshotActivation, sample: u64, rate: u32, fade: Fade) {
        active.from = active.weight(sample);
        active.target = 0.0;
        active.started = sample;
        active.duration = (f64::from(fade.seconds) * f64::from(rate)).round() as u64;
        active.shape = fade.shape;
    }

    pub fn mix(&self, sample: u64) -> BlendedMix {
        let active: Vec<_> = self
            .active
            .values()
            .map(|active| ActiveSnapshot {
                name: active.data.name.clone(),
                weight: active.weight(sample),
                activated_at: active.order,
            })
            .collect();
        let definitions: Vec<_> = self
            .active
            .values()
            .map(|active| active.data.as_ref().clone())
            .collect();
        blend(&active, &definitions)
    }

    pub fn bus_ramps(&self, sample: u64) -> BTreeMap<String, SnapshotRamp> {
        let mut ordered: Vec<_> = self
            .active
            .values()
            .filter(|active| active.target != 0.0 || active.weight(sample) > 0.0)
            .collect();
        ordered.sort_by_key(|active| (active.data.priority, active.order));
        let mut ramps = BTreeMap::new();
        for active in ordered {
            for (bus, db) in &active.data.bus_volumes {
                ramps.insert(
                    bus.clone(),
                    SnapshotRamp {
                        from_db: active.from * db,
                        to_db: active.target * db,
                        start_sample: active.started,
                        end_sample: active.started.saturating_add(active.duration),
                        shape: active.shape,
                    },
                );
            }
        }
        ramps
    }

    pub fn retire_finished(&mut self, sample: u64) {
        self.active
            .retain(|_, active| active.target != 0.0 || active.weight(sample) > 0.0);
    }
}

#[cfg(test)]
#[path = "../tests/mixer/snapshots.rs"]
mod tests;

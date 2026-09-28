use super::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
use crate::event::{ActiveSnapshot, BlendedMix, SnapshotData, blend};
use crate::{AudioError, Fade};
use std::collections::BTreeMap;
use std::sync::Arc;

struct SnapshotActivation {
    data: Arc<SnapshotData>,
    manual: Option<SnapshotClaim>,
    owners: BTreeMap<crate::AudioEventId, SnapshotClaim>,
    order: u64,
}

impl SnapshotActivation {
    fn claims(&self) -> impl Iterator<Item = &SnapshotClaim> {
        self.manual.iter().chain(self.owners.values())
    }

    fn weight(&self, sample: u64) -> f32 {
        self.claims()
            .map(|claim| claim.ramp.weight_at(sample))
            .fold(0.0, f32::max)
    }

    fn audible(&self, sample: u64) -> bool {
        self.claims().any(|claim| claim.audible(sample))
    }
}

struct SnapshotClaim {
    held: bool,
    ramp: SnapshotRamp,
}

impl SnapshotClaim {
    fn new(from: f32, target: f32, start_at: crate::ScheduledTime, rate: u32, fade: Fade) -> Self {
        Self {
            held: true,
            ramp: SnapshotRamp {
                from_weight: from,
                to_weight: target,
                start_at,
                duration_samples: (f64::from(fade.seconds) * f64::from(rate)).round() as u64,
                shape: fade.shape,
            },
        }
    }

    fn audible(&self, sample: u64) -> bool {
        self.ramp.to_weight > 0.0 || self.ramp.weight_at(sample) > 0.0
    }

    fn release(&mut self, sample: u64, rate: u32, fade: Fade) -> u64 {
        *self = Self::new(self.ramp.weight_at(sample), 0.0, sample.into(), rate, fade);
        self.held = false;
        if self.ramp.from_weight == 0.0 {
            sample
        } else {
            sample.saturating_add(self.ramp.duration_samples)
        }
    }
}

#[derive(Default)]
pub(super) struct Snapshots {
    definitions: BTreeMap<String, Arc<SnapshotData>>,
    active: BTreeMap<String, SnapshotActivation>,
    next_order: u64,
    pub applied_volumes: BTreeMap<u32, SnapshotMix>,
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
            .is_some_and(|active| active.audible(sample))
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
        self.activate_data(data, None, sample.into(), rate, 1.0, fade)
    }

    pub fn acquire(
        &mut self,
        data: Arc<SnapshotData>,
        owner: crate::AudioEventId,
        start_at: crate::ScheduledTime,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.activate_data(data, Some(owner), start_at, rate, intensity, fade)
    }

    fn activate_data(
        &mut self,
        data: Arc<SnapshotData>,
        owner: Option<crate::AudioEventId>,
        start_at: crate::ScheduledTime,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let sample = start_at.dsp_sample();
        if let Some(active) = self.active.get(&data.name)
            && active.data != data
            && (!active.owners.is_empty() || (owner.is_some() && active.manual.is_some()))
        {
            return Err(AudioError::InvalidEvent(
                "snapshot definition differs from the active mix".into(),
            ));
        }
        self.next_order = self.next_order.saturating_add(1);
        let active = self
            .active
            .entry(data.name.clone())
            .or_insert_with(|| SnapshotActivation {
                data: data.clone(),
                manual: None,
                owners: BTreeMap::new(),
                order: self.next_order,
            });
        active.data = data;
        if let Some(owner) = owner {
            let from = active
                .owners
                .get(&owner)
                .map_or(0.0, |claim| claim.ramp.weight_at(sample));
            active.owners.insert(
                owner,
                SnapshotClaim::new(from, intensity, start_at, rate, fade),
            );
        } else {
            let from = active
                .manual
                .as_ref()
                .map_or(0.0, |claim| claim.ramp.weight_at(sample));
            active.manual = Some(SnapshotClaim::new(from, 1.0, start_at, rate, fade));
            active.order = self.next_order;
        }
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
        if let Some(manual) = &mut active.manual {
            manual.release(sample, rate, fade);
        }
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
        let claim = self
            .active
            .get_mut(name)
            .and_then(|active| active.owners.get_mut(&owner))
            .filter(|claim| claim.held)
            .ok_or_else(|| AudioError::InvalidEvent("snapshot owner is missing".into()))?;
        Ok(claim.release(sample, rate, fade))
    }

    pub fn set_intensity(
        &mut self,
        name: &str,
        owner: crate::AudioEventId,
        sample: u64,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let claim = self
            .active
            .get_mut(name)
            .and_then(|active| active.owners.get_mut(&owner))
            .filter(|claim| claim.held)
            .ok_or_else(|| AudioError::InvalidEvent("snapshot owner is missing".into()))?;
        let start = if sample < claim.ramp.start_at.dsp_sample() {
            claim.ramp.start_at.clone()
        } else {
            sample.into()
        };
        *claim = SnapshotClaim::new(claim.ramp.weight_at(sample), intensity, start, rate, fade);
        Ok(())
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

    pub fn bus_mixes(&self, sample: u64) -> BTreeMap<String, SnapshotMix> {
        let mut ordered: Vec<_> = self
            .active
            .values()
            .filter(|active| active.audible(sample))
            .collect();
        ordered.sort_by_key(|active| (active.data.priority, active.order));
        let mut layers = BTreeMap::<String, Vec<SnapshotLayer>>::new();
        for active in ordered {
            for (bus, db) in &active.data.bus_volumes {
                layers.entry(bus.clone()).or_default().push(SnapshotLayer {
                    volume_db: *db,
                    ramps: active
                        .claims()
                        .filter(|claim| claim.audible(sample))
                        .map(|claim| claim.ramp.clone())
                        .collect(),
                });
            }
        }
        layers
            .into_iter()
            .map(|(bus, layers)| (bus, SnapshotMix::new(layers)))
            .collect()
    }

    pub fn retire_finished(&mut self, sample: u64) {
        self.active.retain(|_, active| {
            if active
                .manual
                .as_ref()
                .is_some_and(|claim| !claim.held && !claim.audible(sample))
            {
                active.manual = None;
            }
            active
                .owners
                .retain(|_, claim| claim.held || claim.audible(sample));
            active.manual.is_some() || !active.owners.is_empty()
        });
    }
}

#[cfg(test)]
#[path = "../tests/mixer/snapshots.rs"]
mod tests;

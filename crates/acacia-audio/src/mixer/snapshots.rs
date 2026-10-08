use super::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
use crate::event::SnapshotData;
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

    pub fn effect_value(
        &self,
        bus: &str,
        slot: usize,
        index: usize,
        sample: u64,
    ) -> Option<(f32, f32)> {
        self.active
            .values()
            .filter_map(|active| {
                let weight = active.weight(sample);
                if weight <= 0.0 {
                    return None;
                }
                let (_, _, _, value) = active.data.effect_params.iter().rev().find(
                    |(path, effect, parameter, _)| {
                        path == bus
                            && usize::from(*effect) == slot
                            && usize::from(*parameter) == index
                    },
                )?;
                Some((active.data.priority, active.order, *value, weight.min(1.0)))
            })
            .max_by_key(|(priority, order, _, _)| (*priority, *order))
            .map(|(_, _, value, weight)| (value, weight))
    }

    pub fn bus_mix(
        &self,
        bus: &str,
        sample: u64,
        memory: &crate::AudioMemory,
    ) -> Result<SnapshotMix, AudioError> {
        let matching = || {
            self.active
                .values()
                .filter(|active| active.audible(sample))
                .flat_map(|active| {
                    active
                        .data
                        .bus_volumes
                        .iter()
                        .enumerate()
                        .filter(move |(_, (path, _))| path == bus)
                        .map(move |(index, (_, db))| (active, index, *db))
                })
        };
        let mut entries = matching();
        let mut ordered =
            crate::memory::buffer::DspBuffer::try_from_fn(matching().count(), memory, |_| {
                Ok(entries.next().expect("matching layer count"))
            })?;
        ordered.sort_unstable_by_key(|(active, index, _)| {
            (
                active.data.priority,
                active.order,
                &active.data.name,
                *index,
            )
        });
        if ordered.is_empty() {
            return Ok(SnapshotMix::default());
        }
        SnapshotMix::new(
            ordered.iter().map(|(active, _, db)| {
                let mut claims = active.claims().filter(|claim| claim.audible(sample));
                let count = active
                    .claims()
                    .filter(|claim| claim.audible(sample))
                    .count();
                SnapshotLayer::new(
                    *db,
                    (0..count)
                        .map(|_| Ok(claims.next().expect("audible claim count").ramp.clone())),
                    memory,
                )
            }),
            memory,
        )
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

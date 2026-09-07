use super::snapshot_ramp::SnapshotRamp;
use crate::event::{blend, ActiveSnapshot, BlendedMix, SnapshotData};
use crate::AudioError;
use std::collections::BTreeMap;

struct SnapshotActivation {
    data: SnapshotData,
    from: f32,
    target: f32,
    started: u64,
    duration: u64,
    order: u64,
}

impl SnapshotActivation {
    fn weight(&self, sample: u64) -> f32 {
        let weight = if self.duration == 0 {
            1.0
        } else {
            (sample.saturating_sub(self.started) as f64 / self.duration as f64).min(1.0) as f32
        };
        self.from + (self.target - self.from) * weight
    }
}

#[derive(Default)]
pub(super) struct Snapshots {
    active: BTreeMap<String, SnapshotActivation>,
    next_order: u64,
    pub applied_volumes: BTreeMap<u32, SnapshotRamp>,
    pub applied_effects: BTreeMap<(u32, usize, usize), f32>,
}

impl Snapshots {
    pub fn activate(&mut self, data: &SnapshotData, sample: u64, rate: u32) {
        self.next_order = self.next_order.saturating_add(1);
        let from = self
            .active
            .get(&data.name)
            .map_or(0.0, |active| active.weight(sample));
        self.active.insert(
            data.name.clone(),
            SnapshotActivation {
                data: data.clone(),
                from,
                target: 1.0,
                started: sample,
                duration: (f64::from(data.fade_in_seconds) * f64::from(rate)).round() as u64,
                order: self.next_order,
            },
        );
    }

    pub fn deactivate(&mut self, name: &str, sample: u64, rate: u32) -> Result<(), AudioError> {
        let active = self
            .active
            .get_mut(name)
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown active snapshot '{name}'")))?;
        active.from = active.weight(sample);
        active.target = 0.0;
        active.started = sample;
        active.duration =
            (f64::from(active.data.fade_out_seconds) * f64::from(rate)).round() as u64;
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
            .map(|active| active.data.clone())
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

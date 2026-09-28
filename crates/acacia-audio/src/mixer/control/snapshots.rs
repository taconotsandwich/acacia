use super::*;
use crate::event::{EffectParamMix, SnapshotData};
use std::collections::BTreeMap;

impl AudioMixer {
    pub(crate) fn acquire_snapshot_event(
        &mut self,
        owner: crate::AudioEventId,
        data: std::sync::Arc<SnapshotData>,
        start_at: crate::ScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        fade.validate()?;
        self.validate_snapshot(&data)?;
        self.snapshots.retire_finished(self.clock.current_samples());
        self.snapshots
            .acquire(data, owner, start_at, self.sample_rate(), intensity, fade)
    }

    pub(crate) fn set_snapshot_event_intensity(
        &mut self,
        owner: crate::AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.snapshots
            .set_intensity(name, owner, sample, self.sample_rate(), intensity, fade)
    }

    pub(crate) fn release_snapshot_event(
        &mut self,
        owner: crate::AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        fade.validate()?;
        self.snapshots
            .release(name, owner, sample, self.sample_rate(), fade)
    }

    pub fn register_snapshot(&mut self, snapshot: &SnapshotData) -> Result<(), AudioError> {
        self.validate_snapshot(snapshot)?;
        self.snapshots.register(snapshot);
        Ok(())
    }

    pub fn snapshot(&self, name: &str) -> Option<&SnapshotData> {
        self.snapshots.definition(name)
    }

    pub fn snapshot_active(&self, name: &str) -> bool {
        self.snapshots.is_active(name, self.clock.current_samples())
    }

    pub fn activate_snapshot(&mut self, name: &str, fade: Fade) -> Result<(), AudioError> {
        fade.validate()?;
        let snapshot = self
            .snapshot(name)
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown snapshot '{name}'")))?;
        self.validate_snapshot(snapshot)?;
        self.snapshots
            .activate(name, self.clock.current_samples(), self.sample_rate(), fade)
    }

    fn validate_snapshot(&self, snapshot: &SnapshotData) -> Result<(), AudioError> {
        snapshot.validate()?;
        for (path, _) in &snapshot.bus_volumes {
            self.snapshot_bus(path)?;
        }
        for (path, slot, index, _) in &snapshot.effect_params {
            let bus = self.snapshot_bus(path)?;
            self.snapshot_base_param(bus, *slot as usize, *index as usize)?;
        }
        Ok(())
    }

    pub fn deactivate_snapshot(&mut self, name: &str, fade: Fade) -> Result<(), AudioError> {
        fade.validate()?;
        self.snapshots
            .deactivate(name, self.clock.current_samples(), self.sample_rate(), fade)
    }

    pub fn update_snapshots(&mut self) -> Result<(), AudioError> {
        let sample = self.clock.current_samples();
        let mut mixes = self.snapshots.bus_mixes(sample);
        for bus in &self.buses {
            let mix = mixes.remove(&bus.path).unwrap_or_default();
            let previous = self
                .snapshots
                .applied_volumes
                .get(&bus.id.0)
                .cloned()
                .unwrap_or_default();
            if previous != mix {
                self.sender.send(AudioCommand::SetBusSnapshot {
                    bus: bus.id,
                    mix: mix.clone(),
                })?;
                self.snapshots.applied_volumes.insert(bus.id.0, mix);
            }
        }
        let mix = self.snapshots.mix(sample);
        let mut effective = BTreeMap::new();
        for entry in &mix.effect_params {
            let bus = self.snapshot_bus(&entry.bus)?;
            let slot = entry.slot as usize;
            let index = entry.index as usize;
            let Ok(base) = self.snapshot_base_param(bus, slot, index) else {
                continue;
            };
            let value = self.clamp_effect_value(bus, slot, index, blend_value(base, entry))?;
            effective.insert((bus.0, slot, index), value);
        }
        for &(bus, slot, index) in self.snapshots.applied_effects.keys() {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                effective.entry((bus, slot, index))
                && let Ok(base) = self.snapshot_base_param(BusId(bus), slot, index)
            {
                entry.insert(base);
            }
        }
        for (&(bus, slot, index), &value) in &effective {
            let last = self
                .snapshots
                .applied_effects
                .get(&(bus, slot, index))
                .copied()
                .or_else(|| self.snapshot_base_param(BusId(bus), slot, index).ok());
            if last != Some(value) {
                self.sender.send(AudioCommand::SetBusEffectParam {
                    bus: BusId(bus),
                    slot,
                    index,
                    value: value.into(),
                })?;
            }
            self.snapshots
                .applied_effects
                .insert((bus, slot, index), value);
        }
        self.snapshots.applied_effects.retain(|key, _| {
            mix.effect_params.iter().any(|entry| {
                self.buses
                    .iter()
                    .any(|bus| bus.id.0 == key.0 && bus.path == entry.bus)
                    && key.1 == entry.slot as usize
                    && key.2 == entry.index as usize
            })
        });
        self.snapshots.retire_finished(sample);
        Ok(())
    }

    pub(super) fn snapshot_effect_value(
        &self,
        bus: BusId,
        slot: usize,
        index: usize,
        base: f32,
    ) -> f32 {
        let Some(bus) = self.bus(bus) else {
            return base;
        };
        let mix = self.snapshots.mix(self.clock.current_samples());
        mix.effect_params
            .iter()
            .find(|entry| {
                entry.bus == bus.path
                    && entry.slot as usize == slot
                    && entry.index as usize == index
            })
            .map_or(base, |entry| blend_value(base, entry))
    }

    pub(super) fn clamp_effect_value(
        &self,
        bus: BusId,
        slot: usize,
        index: usize,
        value: f32,
    ) -> Result<f32, AudioError> {
        let effect = self
            .bus(bus)
            .and_then(|bus| bus.effects.get(slot))
            .and_then(Option::as_ref)
            .ok_or_else(|| invalid("slot", "no effect in slot"))?;
        effect
            .clamp_value(index, value.into())?
            .float()
            .ok_or_else(|| invalid("snapshot", "requires a float parameter"))
    }

    fn snapshot_base_param(
        &self,
        bus: BusId,
        slot: usize,
        index: usize,
    ) -> Result<f32, AudioError> {
        self.bus(bus)
            .and_then(|bus| bus.effects.get(slot))
            .and_then(Option::as_ref)
            .and_then(|effect| effect.values.get(index))
            .and_then(|value| value.float())
            .ok_or_else(|| invalid("snapshot", "unknown effect parameter"))
    }
    fn snapshot_bus(&self, path: &str) -> Result<BusId, AudioError> {
        self.find_bus(path)
            .ok_or_else(|| AudioError::InvalidBus(path.into()))
    }
}

fn blend_value(base: f32, entry: &EffectParamMix) -> f32 {
    base + (entry.value - base) * entry.weight
}

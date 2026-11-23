use super::*;
use crate::mixer::control::effect_control::EffectControlInternal as _;
use acacia_audio_mixer::event::snapshot::SnapshotData;

impl AudioMixer {
    pub fn register_snapshot(&mut self, snapshot: &SnapshotData) -> Result<(), AudioError> {
        self.validate_snapshot(snapshot)?;
        self.snapshots.register(snapshot)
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
        for bus in &mut self.buses {
            let mix = self.snapshots.bus_mix(&bus.path, sample, &self.memory)?;
            if bus.snapshot_mix != mix {
                self.sender.send(AudioCommand::SetBusSnapshot {
                    bus: bus.id,
                    mix: mix.clone(),
                })?;
                bus.snapshot_mix = mix;
            }
        }
        let mut order = [0; acacia_audio_mixer::mixer::topology::MAX_BUSES];
        for (index, slot) in order[..self.buses.len()].iter_mut().enumerate() {
            *slot = index;
        }
        order[..self.buses.len()].sort_unstable_by_key(|index| self.buses[*index].id.0);
        for index in &order[..self.buses.len()] {
            let bus = &mut self.buses[*index];
            for (slot, effect) in bus.effects.iter_mut().enumerate() {
                let Some(effect) = effect else { continue };
                for index in 0..effect.values.len() {
                    let Some(base) = effect.values[index].float() else {
                        continue;
                    };
                    let entry = self.snapshots.effect_value(&bus.path, slot, index, sample);
                    let previous = effect.snapshot_values[index];
                    if entry.is_none() && previous.is_none() {
                        continue;
                    }
                    let value = entry.map_or(base, |cover| cover.over(base));
                    let value = effect
                        .clamp_value(index, value.into())?
                        .float()
                        .ok_or_else(|| invalid("snapshot", "requires a float parameter"))?;
                    if previous.unwrap_or(base) != value {
                        self.sender.send(AudioCommand::SetBusEffectParam {
                            bus: bus.id,
                            slot,
                            index,
                            value: value.into(),
                        })?;
                    }
                    effect.snapshot_values[index] = entry.map(|_| value);
                }
            }
        }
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
        self.bus(bus)
            .and_then(|bus| {
                self.snapshots
                    .effect_value(&bus.path, slot, index, self.clock.current_samples())
            })
            .map_or(base, |cover| cover.over(base))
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

pub trait AudioMixerInternal: Sized {
    fn acquire_snapshot_event(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        data: std::sync::Arc<SnapshotData>,
        start_at: acacia_audio_mixer::clock::ScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError>;

    fn release_snapshot_event(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError>;

    fn set_snapshot_event_intensity(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError>;
}

impl AudioMixerInternal for AudioMixer {
    fn acquire_snapshot_event(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        data: std::sync::Arc<SnapshotData>,
        start_at: acacia_audio_mixer::clock::ScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        fade.validate()?;
        self.validate_snapshot(&data)?;
        self.snapshots.retire_finished(self.clock.current_samples());
        self.snapshots
            .acquire(data, owner, start_at, self.sample_rate(), intensity, fade)
    }

    fn release_snapshot_event(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        fade.validate()?;
        self.snapshots
            .release(name, owner, sample, self.sample_rate(), fade)
    }

    fn set_snapshot_event_intensity(
        &mut self,
        owner: acacia_audio_mixer::event::AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.snapshots
            .set_intensity(name, owner, sample, self.sample_rate(), intensity, fade)
    }
}

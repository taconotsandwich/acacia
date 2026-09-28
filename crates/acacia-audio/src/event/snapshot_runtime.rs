use acacia_loader::{Handle, HandleState};

use super::{AudioEventId, AudioEvents, EventInstance, EventState, Instrument, SnapshotData};
use crate::{AudioError, AudioMixer, AudioState, BeatClock, Fade};

pub(super) struct SnapshotState {
    pending: Option<Handle<SnapshotData>>,
    name: Option<String>,
    fade_out: Fade,
    release_at: Option<u64>,
    intensity: f32,
    pending_fade: Option<Fade>,
}

impl Default for SnapshotState {
    fn default() -> Self {
        Self {
            pending: None,
            name: None,
            fade_out: Fade::NONE,
            release_at: None,
            intensity: 1.0,
            pending_fade: None,
        }
    }
}

impl SnapshotState {
    pub(super) fn reset(&mut self) {
        *self = Self {
            intensity: self.intensity,
            ..Self::default()
        };
    }
}

impl AudioEvents {
    /// Desired local weight of a snapshot instrument, in 0..=1. Independent
    /// instances of the same snapshot contribute their maximum current weight.
    pub fn snapshot_intensity(&self, id: AudioEventId) -> Result<f32, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| super::parameter_value::invalid("unknown or released event"))?;
        if !matches!(instance.definition.instrument, Instrument::Snapshot { .. }) {
            return Err(super::parameter_value::invalid(
                "event is not a snapshot instrument",
            ));
        }
        Ok(instance.snapshot.intensity)
    }

    /// Set this instance's weight without affecting other snapshot owners.
    /// Applied on the next update, no earlier than its quantized start. A
    /// pre-start call overrides the asset's attack with this fade. Fades follow
    /// the DSP clock even while paused. The target survives stop/restart; the
    /// next restart uses the asset's attack unless another fade is requested.
    pub fn set_snapshot_intensity(
        &mut self,
        id: AudioEventId,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        if !(0.0..=1.0).contains(&intensity) {
            return Err(super::parameter_value::invalid(
                "snapshot intensity must be finite and in 0..=1",
            ));
        }
        fade.validate()?;
        let instance = self.instance_mut(id)?;
        if !matches!(instance.definition.instrument, Instrument::Snapshot { .. }) {
            return Err(super::parameter_value::invalid(
                "event is not a snapshot instrument",
            ));
        }
        if instance.state == EventState::Stopping {
            return Err(super::parameter_value::invalid("snapshot is stopping"));
        }
        instance.snapshot.intensity = intensity;
        instance.snapshot.pending_fade = Some(fade);
        Ok(())
    }

    pub(super) fn update_snapshot_instrument(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        audio: &AudioState,
        mixer: &mut AudioMixer,
        beat: &mut BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        let sample = beat.clock_sample();
        let last = instance.last_sample.replace(sample).unwrap_or(sample);
        if !instance.paused()
            && instance.state != EventState::Stopping
            && let Some(start) = &instance.start_at
        {
            let delta = sample.saturating_sub(last.max(start.dsp_sample())) as f64
                / f64::from(beat.sample_rate());
            instance.timeline += delta;
            instance.played_seconds += delta;
            for value in &mut instance.parameters {
                value.advance(delta as f32);
            }
        }
        let Instrument::Snapshot {
            snapshot,
            duration_seconds,
        } = &instance.definition.instrument
        else {
            unreachable!()
        };
        if (instance.key_off
            || duration_seconds.is_some_and(|seconds| instance.timeline >= f64::from(seconds)))
            && instance.state != EventState::Stopping
        {
            instance.state = EventState::Stopping;
            instance.stop_fade = instance.snapshot.fade_out;
        }
        if instance.state == EventState::Stopping {
            if let Some(name) = &instance.snapshot.name {
                if instance.snapshot.release_at.is_none() {
                    instance.snapshot.release_at =
                        Some(mixer.release_snapshot_event(id, name, sample, instance.stop_fade)?);
                }
                mixer.update_snapshots()?;
                if sample < instance.snapshot.release_at.unwrap_or(sample) {
                    return Ok(());
                }
            }
            self.finish_instance(id, instance);
            return Ok(());
        }
        if instance.snapshot.name.is_none() {
            if instance.paused() {
                return Ok(());
            }
            if instance.snapshot.pending.is_none() {
                instance.snapshot.pending = Some(resolve(snapshot)?);
            }
            let handle = instance
                .snapshot
                .pending
                .as_ref()
                .expect("snapshot asset handle");
            if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "snapshot asset is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(data) = handle.get() else {
                return Ok(());
            };
            let start = instance.scheduled_start(audio, beat)?;
            mixer.acquire_snapshot_event(
                id,
                data.clone(),
                start.clone(),
                instance.snapshot.intensity,
                instance
                    .snapshot
                    .pending_fade
                    .unwrap_or(Fade::linear(data.fade_in_seconds)),
            )?;
            instance.snapshot.name = Some(data.name.clone());
            instance.snapshot.fade_out = Fade::linear(data.fade_out_seconds);
            instance.snapshot.pending = None;
            instance.snapshot.pending_fade = None;
            instance.start_at = Some(start);
            instance.requested_start = None;
            instance.spawned = 1;
        }
        if let Some(fade) = instance.snapshot.pending_fade {
            mixer.set_snapshot_event_intensity(
                id,
                instance
                    .snapshot
                    .name
                    .as_deref()
                    .expect("active snapshot name"),
                sample,
                instance.snapshot.intensity,
                fade,
            )?;
            instance.snapshot.pending_fade = None;
        }
        self.apply_automation(instance, mixer)?;
        mixer.update_snapshots()?;
        instance.state = if instance
            .start_at
            .as_ref()
            .is_some_and(|start| start.dsp_sample() > sample)
        {
            EventState::Playing
        } else {
            // Effect-only snapshots and paused buses may never evaluate a
            // bus gain. Successful control dispatch also consumes the start.
            if let Some(at) = &instance.start_at {
                at.trigger();
            }
            EventState::Sustaining
        };
        Ok(())
    }
}

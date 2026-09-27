use acacia_loader::{Handle, HandleState};

use super::{AudioEventId, AudioEvents, EventInstance, EventState, Instrument, SnapshotData};
use crate::{AudioError, AudioMixer, BeatClock, Fade};

#[derive(Default)]
pub(super) struct SnapshotState {
    pending: Option<Handle<SnapshotData>>,
    name: Option<String>,
    fade_out: Fade,
    release_at: Option<u64>,
}

impl AudioEvents {
    pub(super) fn update_snapshot_instrument(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        mixer: &mut AudioMixer,
        beat: &BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        let sample = beat.clock_sample();
        let last = instance.last_sample.replace(sample).unwrap_or(sample);
        if !instance.paused()
            && instance.state != EventState::Stopping
            && let Some(start) = instance.start_sample
        {
            let delta =
                sample.saturating_sub(last.max(start)) as f64 / f64::from(beat.sample_rate());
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
            let start = beat.quantize(
                instance
                    .requested_start
                    .unwrap_or(crate::Quantization::Immediate),
            );
            mixer.acquire_snapshot_event(
                id,
                data.clone(),
                start,
                Fade::linear(data.fade_in_seconds),
            )?;
            instance.snapshot.name = Some(data.name.clone());
            instance.snapshot.fade_out = Fade::linear(data.fade_out_seconds);
            instance.snapshot.pending = None;
            instance.start_sample = Some(start);
            instance.requested_start = None;
            instance.spawned = 1;
        }
        self.apply_automation(instance, mixer)?;
        mixer.update_snapshots()?;
        instance.state = if instance.start_sample.is_some_and(|start| start > sample) {
            EventState::Playing
        } else {
            EventState::Sustaining
        };
        Ok(())
    }
}

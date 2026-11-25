use super::AudioMixer;
use crate::inspection::AudioBusInspection;
use acacia_audio_clock::{Fade, ScheduledTime, SendTap};
use acacia_audio_core::{AudioError, AudioEventId, AudioMemory, BusId};
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::snapshot::SnapshotData;
use acacia_audio_mixer::mixer::control::RenderResources;
use acacia_audio_mixer::mixer::graph::BusGraph;
use std::sync::Arc;

pub trait AudioMixerInternal: Sized {
    fn reset_graph(
        config: &AudioConfig,
        resources: &RenderResources,
        memory: &AudioMemory,
    ) -> Result<Box<BusGraph>, AudioError>;

    fn inspect_buses(&self) -> Vec<AudioBusInspection>;

    fn get_send(&self, source: BusId, target: BusId) -> Option<(f32, SendTap)>;

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<SnapshotData>,
        start_at: ScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError>;

    fn release_snapshot_event(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError>;

    fn set_snapshot_event_intensity(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError>;
}

impl AudioMixerInternal for AudioMixer {
    fn reset_graph(
        config: &AudioConfig,
        resources: &RenderResources,
        memory: &AudioMemory,
    ) -> Result<Box<BusGraph>, AudioError> {
        AudioMixer::reset_graph(config, resources, memory)
    }

    fn inspect_buses(&self) -> Vec<AudioBusInspection> {
        AudioMixer::inspect_buses(self)
    }

    fn get_send(&self, source: BusId, target: BusId) -> Option<(f32, SendTap)> {
        AudioMixer::get_send(self, source, target)
    }

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<SnapshotData>,
        start_at: ScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        AudioMixer::acquire_snapshot_event(self, owner, data, start_at, intensity, fade)
    }

    fn release_snapshot_event(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        AudioMixer::release_snapshot_event(self, owner, name, sample, fade)
    }

    fn set_snapshot_event_intensity(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        AudioMixer::set_snapshot_event_intensity(self, owner, name, sample, intensity, fade)
    }
}

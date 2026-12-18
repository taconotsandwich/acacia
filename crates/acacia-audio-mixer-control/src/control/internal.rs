use super::AudioMixer;
use crate::inspection::AudioBusInspection;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{AudioScheduledTime, AudioSendTap, Fade};
use acacia_audio_core::{AudioError, AudioEventId, AudioMemory, BusId};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::mixer::control::RenderResources;
use acacia_audio_mixer::mixer::graph::BusGraph;
use std::sync::Arc;

pub trait AudioMixerInternal: Sized {
    fn reset_graph(
        config: &AudioMixerSettings,
        resources: &RenderResources,
        memory: &AudioMemory,
    ) -> Result<Box<BusGraph>, AudioError>;

    fn inspect_buses(&self) -> Vec<AudioBusInspection>;

    fn get_send(&self, source: BusId, target: BusId) -> Option<(f32, AudioSendTap)>;

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<AudioSnapshot>,
        start_at: AudioScheduledTime,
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

    /// The memory budget the mixer reserves from.
    fn memory(&self) -> &AudioMemory;

    /// The render resources the mixer was built for.
    fn render_resources(&self) -> &RenderResources;

    /// Drop bus PCM subscriptions whose reader is gone.
    fn reap_pcm(&mut self);
}

impl<H: ControlHost> AudioMixerInternal for AudioMixer<H> {
    fn reset_graph(
        config: &AudioMixerSettings,
        resources: &RenderResources,
        memory: &AudioMemory,
    ) -> Result<Box<BusGraph>, AudioError> {
        AudioMixer::<H>::reset_graph(config, resources, memory)
    }

    fn inspect_buses(&self) -> Vec<AudioBusInspection> {
        AudioMixer::<H>::inspect_buses(self)
    }

    fn get_send(&self, source: BusId, target: BusId) -> Option<(f32, AudioSendTap)> {
        AudioMixer::<H>::get_send(self, source, target)
    }

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<AudioSnapshot>,
        start_at: AudioScheduledTime,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::acquire_snapshot_event(self, owner, data, start_at, intensity, fade)
    }

    fn release_snapshot_event(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        AudioMixer::<H>::release_snapshot_event(self, owner, name, sample, fade)
    }

    fn set_snapshot_event_intensity(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::set_snapshot_event_intensity(self, owner, name, sample, intensity, fade)
    }

    fn memory(&self) -> &AudioMemory {
        &self.memory
    }

    fn render_resources(&self) -> &RenderResources {
        &self.resources
    }

    fn reap_pcm(&mut self) {
        AudioMixer::<H>::reap_pcm(self)
    }
}

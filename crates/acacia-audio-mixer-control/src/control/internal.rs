use super::{AudioEffectLoadState, AudioMixer, Sidechain};
use crate::inspection::AudioBusInspection;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{AudioEffect, AudioFade, AudioScheduledTime, AudioSendTap};
use acacia_audio_core::{AudioBusId, AudioError, AudioEventId, AudioMemory};
use acacia_audio_dsp::processor::NativeEffectFactory;
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectProcessor};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::mixer::control::RenderResources;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_voice::voice::modulation::{AudioModulation, AudioModulator};
use acacia_audio_voice::voice::preset::AudioPreset;
use std::sync::Arc;

/// Mixer calls for engine crates only: the graph reset, inspection and
/// snapshot events, and the bus structure edits (effects, presets, sends,
/// sidechains, modulators and snapshot registration) that the mixer
/// settings and the authoring tools own and scripts never make.
pub trait AudioMixerInternal: Sized {
    fn reset_graph(
        config: &AudioMixerSettings,
        resources: &RenderResources,
        memory: &AudioMemory,
    ) -> Result<Box<BusGraph>, AudioError>;

    fn inspect_buses(&self) -> Vec<AudioBusInspection>;

    fn get_send(&self, source: AudioBusId, target: AudioBusId) -> Option<(f32, AudioSendTap)>;

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<AudioSnapshot>,
        start_at: AudioScheduledTime,
        intensity: f32,
        fade: AudioFade,
    ) -> Result<(), AudioError>;

    fn release_snapshot_event(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        fade: AudioFade,
    ) -> Result<u64, AudioError>;

    fn set_snapshot_event_intensity(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: AudioFade,
    ) -> Result<(), AudioError>;

    /// The memory budget the mixer reserves from.
    fn memory(&self) -> &AudioMemory;

    /// The render resources the mixer was built for.
    fn render_resources(&self) -> &RenderResources;

    /// Drop bus PCM subscriptions whose reader is gone.
    fn reap_pcm(&mut self);

    /// Install, replace or clear the effect in one slot of a bus.
    fn set_effect(
        &mut self,
        bus: AudioBusId,
        slot: usize,
        config: Option<&AudioEffectConfig>,
    ) -> Result<(), AudioError>;

    /// Install a built-in effect in the first free slot of a bus.
    fn add_effect(&mut self, bus: AudioBusId, config: &AudioEffectConfig) -> Result<AudioEffect, AudioError>;

    /// Install a custom effect in the first free slot of a bus. `build`
    /// receives the block size, the output channel count and the sample rate
    /// of the live output, so the effect allocates every buffer there and
    /// never on the render thread. The effect reports
    /// `AudioEffectKind::Custom`.
    fn add_custom_effect(
        &mut self,
        bus: AudioBusId,
        build: impl FnOnce(usize, usize, u32) -> Box<dyn AudioEffectProcessor>,
    ) -> Result<AudioEffect, AudioError>;

    /// Install a registered native effect in the first free slot of a bus.
    fn add_native_effect(&mut self, bus: AudioBusId, factory: &NativeEffectFactory) -> Result<AudioEffect, AudioError>;

    /// Move a bus effect to a zero-based position within the occupied chain.
    fn move_effect(&mut self, handle: AudioEffect, position: usize) -> Result<(), AudioError>;

    /// Remove an effect installed on a bus.
    fn remove_effect(&mut self, handle: AudioEffect) -> Result<(), AudioError>;

    /// Route an external sidechain detector bus into a multiband dynamics effect.
    fn set_effect_sidechain(&mut self, handle: AudioEffect, key: Option<AudioBusId>) -> Result<(), AudioError>;

    /// Replace the effect chain, sends and modulators of a bus with a preset.
    fn apply_preset(&mut self, bus: AudioBusId, preset: &AudioPreset) -> Result<(), AudioError>;

    /// Current asset load state of a bus's pending preset.
    fn preset_load_state(&self, bus: AudioBusId) -> Option<&AudioEffectLoadState>;

    fn set_send(
        &mut self,
        source: AudioBusId,
        target: AudioBusId,
        level: f32,
        tap: AudioSendTap,
    ) -> Result<(), AudioError>;

    fn remove_send(&mut self, source: AudioBusId, target: AudioBusId, tap: AudioSendTap) -> Result<(), AudioError>;

    fn set_sidechain(&mut self, bus: AudioBusId, key: AudioBusId, settings: Sidechain) -> Result<(), AudioError>;

    fn clear_sidechain(&mut self, bus: AudioBusId) -> Result<(), AudioError>;

    /// Install or clear a sample-rate bus modulator. Supports gain, insert
    /// parameters and sends. Pause (including a paused ancestor) freezes
    /// phase; mute, solo and a missing send do not. Replacement restarts
    /// phase.
    fn set_modulator(
        &mut self,
        bus: AudioBusId,
        slot: usize,
        modulator: Option<AudioModulator>,
    ) -> Result<Option<AudioModulation>, AudioError>;

    fn register_snapshot(&mut self, snapshot: &AudioSnapshot) -> Result<(), AudioError>;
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

    fn get_send(&self, source: AudioBusId, target: AudioBusId) -> Option<(f32, AudioSendTap)> {
        AudioMixer::<H>::get_send(self, source, target)
    }

    fn acquire_snapshot_event(
        &mut self,
        owner: AudioEventId,
        data: Arc<AudioSnapshot>,
        start_at: AudioScheduledTime,
        intensity: f32,
        fade: AudioFade,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::acquire_snapshot_event(self, owner, data, start_at, intensity, fade)
    }

    fn release_snapshot_event(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        fade: AudioFade,
    ) -> Result<u64, AudioError> {
        AudioMixer::<H>::release_snapshot_event(self, owner, name, sample, fade)
    }

    fn set_snapshot_event_intensity(
        &mut self,
        owner: AudioEventId,
        name: &str,
        sample: u64,
        intensity: f32,
        fade: AudioFade,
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

    fn set_effect(
        &mut self,
        bus: AudioBusId,
        slot: usize,
        config: Option<&AudioEffectConfig>,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::set_effect(self, bus, slot, config)
    }

    fn add_effect(&mut self, bus: AudioBusId, config: &AudioEffectConfig) -> Result<AudioEffect, AudioError> {
        AudioMixer::<H>::add_effect(self, bus, config)
    }

    fn add_custom_effect(
        &mut self,
        bus: AudioBusId,
        build: impl FnOnce(usize, usize, u32) -> Box<dyn AudioEffectProcessor>,
    ) -> Result<AudioEffect, AudioError> {
        AudioMixer::<H>::add_custom_effect(self, bus, build)
    }

    fn add_native_effect(&mut self, bus: AudioBusId, factory: &NativeEffectFactory) -> Result<AudioEffect, AudioError> {
        AudioMixer::<H>::add_native_effect(self, bus, factory)
    }

    fn move_effect(&mut self, handle: AudioEffect, position: usize) -> Result<(), AudioError> {
        AudioMixer::<H>::move_effect(self, handle, position)
    }

    fn remove_effect(&mut self, handle: AudioEffect) -> Result<(), AudioError> {
        AudioMixer::<H>::remove_effect(self, handle)
    }

    fn set_effect_sidechain(&mut self, handle: AudioEffect, key: Option<AudioBusId>) -> Result<(), AudioError> {
        AudioMixer::<H>::set_effect_sidechain(self, handle, key)
    }

    fn apply_preset(&mut self, bus: AudioBusId, preset: &AudioPreset) -> Result<(), AudioError> {
        AudioMixer::<H>::apply_preset(self, bus, preset)
    }

    fn preset_load_state(&self, bus: AudioBusId) -> Option<&AudioEffectLoadState> {
        AudioMixer::<H>::preset_load_state(self, bus)
    }

    fn set_send(
        &mut self,
        source: AudioBusId,
        target: AudioBusId,
        level: f32,
        tap: AudioSendTap,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::set_send(self, source, target, level, tap)
    }

    fn remove_send(&mut self, source: AudioBusId, target: AudioBusId, tap: AudioSendTap) -> Result<(), AudioError> {
        AudioMixer::<H>::remove_send(self, source, target, tap)
    }

    fn set_sidechain(&mut self, bus: AudioBusId, key: AudioBusId, settings: Sidechain) -> Result<(), AudioError> {
        AudioMixer::<H>::set_sidechain(self, bus, key, settings)
    }

    fn clear_sidechain(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        AudioMixer::<H>::clear_sidechain(self, bus)
    }

    fn set_modulator(
        &mut self,
        bus: AudioBusId,
        slot: usize,
        modulator: Option<AudioModulator>,
    ) -> Result<Option<AudioModulation>, AudioError> {
        AudioMixer::<H>::set_modulator(self, bus, slot, modulator)
    }

    fn register_snapshot(&mut self, snapshot: &AudioSnapshot) -> Result<(), AudioError> {
        AudioMixer::<H>::register_snapshot(self, snapshot)
    }
}

#[cfg(test)]
#[path = "../tests/control/internal.rs"]
mod tests;

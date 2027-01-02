use super::{AudioEffectLoadState, AudioMixer, BusInfo, EffectControl, MixerParts, Sidechain, VcaInfo};
use crate::inspection::AudioBusInspection;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{
    AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AudioEffect, AudioFade, AudioScheduledTime,
    AudioSendTap,
};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioEventId, AudioMemory, AudioVcaId};
use acacia_audio_dsp::processor::NativeEffectFactory;
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::effects::{
    AudioEffectConfig, AudioEffectKind, AudioEffectParameterValue, AudioEffectProcessor,
};
use acacia_audio_mixer::BusHdrInspection;
use acacia_audio_mixer::config::{AudioMixerSettings, BusSend};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationStatus;
use acacia_audio_mixer::mixer::control::RenderResources;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::mixer::graph::meter::BusMeterSnapshot;
use acacia_audio_mixer::processor::shared::AudioProcessors;
use acacia_audio_voice::voice::modulation::{AudioModulation, AudioModulator};
use acacia_audio_voice::voice::preset::AudioPreset;
#[cfg(feature = "convolution")]
use acacia_loader::Handle;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Mixer calls for engine crates only: the graph reset, inspection and
/// snapshot events, the bus structure edits (effects, presets, sends,
/// sidechains, modulators and snapshot registration) that the mixer
/// settings and the authoring tools own and scripts never make, and the
/// calls that name a bus, VCA, effect, modulator or curve by its id, which
/// scripts make on the handle.
pub trait AudioMixerInternal: Sized {
    /// What the mixer's effects and banks are prepared for.
    type Host: ControlHost;

    /// Build the control side of a mixer from what its owner holds.
    fn new(parts: MixerParts<'_, Self::Host>, config: &AudioMixerSettings) -> Result<Self, AudioError>;

    /// The registry the mixer takes registered processors from.
    fn processors(&self) -> &AudioProcessors<Self::Host>;

    /// The rate the mixer renders at, in Hz.
    fn sample_rate(&self) -> u32;

    /// What the render thread last reported of the latency compensation.
    fn latency_compensation(&self) -> LatencyCompensationStatus;

    /// Sidechain signals use one fixed render block of delay, in DSP samples.
    fn modulation_latency_frames(&self) -> usize;

    /// Start new cost windows for every bus and its effects. Signal meters and
    /// processor state are preserved; in-flight old measurements are discarded.
    fn reset_costs(&self);

    /// The registered snapshot called `name`.
    fn snapshot(&self, name: &str) -> Option<&AudioSnapshot>;

    /// Send the render thread what the active snapshots now add to the mix.
    fn update_snapshots(&mut self) -> Result<(), AudioError>;

    /// Prepare the impulse responses and presets whose assets arrived. `resolve`
    /// answers the clip of a reference no bank holds.
    #[cfg(feature = "convolution")]
    fn update_impulse_responses(&mut self, resolve: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>);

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

    /// Every bus, the master first.
    fn buses(&self) -> &[BusInfo];

    /// Every VCA, in id order.
    fn vcas(&self) -> &[VcaInfo];

    /// The bus `id` names, `None` for an unknown one.
    fn bus(&self, id: AudioBusId) -> Option<&BusInfo>;

    /// Linear volume of a bus.
    fn bus_volume(&self, id: AudioBusId) -> Option<f32>;

    /// Whether a bus is muted.
    fn bus_muted(&self, id: AudioBusId) -> Option<bool>;

    /// Whether a bus is in the solo set.
    fn bus_soloed(&self, id: AudioBusId) -> Option<bool>;

    /// Whether a bus is paused.
    fn bus_paused(&self, id: AudioBusId) -> Option<bool>;

    /// The bus at `path`.
    fn find_bus(&self, path: &str) -> Option<AudioBusId>;

    /// The VCA called `name`.
    fn find_vca(&self, name: &str) -> Option<AudioVcaId>;

    /// The VCA `id` names, `None` for an unknown one.
    fn vca(&self, id: AudioVcaId) -> Option<&VcaInfo>;

    /// Linear volume of a VCA.
    fn vca_volume(&self, id: AudioVcaId) -> Option<f32>;

    /// The levels a bus last rendered.
    fn bus_meter(&self, id: AudioBusId) -> Option<BusMeterSnapshot>;

    /// The bus's HDR window as the render last ran it, if it has one.
    fn bus_hdr(&self, id: AudioBusId) -> Option<BusHdrInspection>;

    /// Set the linear volume of a bus, reached over `fade`.
    fn set_bus_volume(&mut self, bus: AudioBusId, volume: f32, fade: AudioFade) -> Result<(), AudioError>;

    /// Mute or unmute a bus.
    fn set_bus_muted(&mut self, bus: AudioBusId, muted: bool) -> Result<(), AudioError>;

    /// Add or remove a bus from the solo set. Solo includes its descendants,
    /// incoming audio paths, and effect returns. Other paths keep advancing;
    /// their output cannot enter the selected mix. Mute and pause still apply.
    fn set_bus_soloed(&mut self, bus: AudioBusId, soloed: bool) -> Result<(), AudioError>;

    /// Pause or resume a bus.
    fn set_bus_paused(&mut self, bus: AudioBusId, paused: bool) -> Result<(), AudioError>;

    /// Set the linear volume of a VCA, reached over `fade`.
    fn set_vca_volume(&mut self, vca: AudioVcaId, volume: f32, fade: AudioFade) -> Result<(), AudioError>;

    /// The control state of a bus effect, `None` for a stale handle.
    fn effect(&self, handle: AudioEffect) -> Option<&EffectControl>;

    /// The effect in one slot of a bus.
    fn effect_handle(&self, bus: AudioBusId, slot: usize) -> Option<AudioEffect>;

    /// Zero-based processing position, independent of the handle's storage slot.
    fn effect_position(&self, handle: AudioEffect) -> Option<usize>;

    /// How many effects a bus holds.
    fn effect_count(&self, bus: AudioBusId) -> Result<usize, AudioError>;

    /// The kind of a bus effect.
    fn effect_kind(&self, handle: AudioEffect) -> Option<AudioEffectKind>;

    /// The current value of one parameter of a bus effect.
    fn effect_param(&self, handle: AudioEffect, index: usize) -> Option<AudioEffectParameterValue<'_>>;

    /// Set one parameter of a bus effect.
    fn set_effect_param<'a>(
        &mut self,
        handle: AudioEffect,
        index: usize,
        value: impl Into<AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError>;

    /// Bypass a bus effect, or put it back.
    fn set_effect_bypass(&mut self, handle: AudioEffect, bypass: bool) -> Result<(), AudioError>;

    /// Load `clip` as the impulse response of a convolution reverb.
    fn set_impulse_response(&mut self, handle: AudioEffect, clip: &AudioClip) -> Result<(), AudioError>;

    /// What a bus effect costs the render thread.
    fn effect_cost(&self, handle: AudioEffect) -> Option<CpuCost>;

    /// Start a new cost window for a bus effect.
    fn reset_effect_cost(&self, handle: AudioEffect) -> Result<(), AudioError>;

    /// Intrinsic processing delay in output frames, as reported by the
    /// latest rendered block, or the prepared effect before its first block.
    fn effect_latency_frames(&self, handle: AudioEffect) -> Option<usize>;

    /// The summed intrinsic delay of the effects of a bus, in output frames.
    fn bus_effect_latency_frames(&self, bus: AudioBusId) -> Option<usize>;

    /// Every send between buses.
    fn sends(&self) -> impl Iterator<Item = &BusSend>;

    /// The level of one send, `None` when it is not installed.
    fn send_level(&self, source: AudioBusId, target: AudioBusId, tap: AudioSendTap) -> Option<f32>;

    /// The modulator in one slot of a bus, `None` for an empty slot.
    fn modulator_handle(&self, bus: AudioBusId, slot: usize) -> Result<Option<AudioModulation>, AudioError>;

    /// The definition a bus modulator was installed with.
    fn modulator(&self, handle: AudioModulation) -> Result<AudioModulator, AudioError>;

    /// Reset phase, seed and sidechain history, preserving the installation.
    fn restart_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError>;

    /// Release AHDSR from its current level. Other sources reject release.
    fn release_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError>;

    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    fn schedule_automation(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError>;

    /// The points of a scheduled curve.
    fn automation_points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError>;

    /// Replace the points of a scheduled curve.
    fn replace_automation(
        &mut self,
        handle: AudioAutomation,
        points: &[AudioAutomationPoint],
    ) -> Result<(), AudioError>;

    /// Add a point to a scheduled curve.
    fn add_automation_point(&mut self, handle: AudioAutomation, point: AudioAutomationPoint) -> Result<(), AudioError>;

    /// Remove the points of a scheduled curve in a range of samples.
    fn remove_automation_points(
        &mut self,
        handle: AudioAutomation,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError>;

    /// Remove a scheduled curve.
    fn cancel_automation(&mut self, handle: AudioAutomation) -> Result<(), AudioError>;
}

impl<H: ControlHost> AudioMixerInternal for AudioMixer<H> {
    type Host = H;

    fn new(parts: MixerParts<'_, H>, config: &AudioMixerSettings) -> Result<Self, AudioError> {
        AudioMixer::<H>::new(parts, config)
    }

    fn processors(&self) -> &AudioProcessors<H> {
        AudioMixer::<H>::processors(self)
    }

    fn sample_rate(&self) -> u32 {
        AudioMixer::<H>::sample_rate(self)
    }

    fn latency_compensation(&self) -> LatencyCompensationStatus {
        AudioMixer::<H>::latency_compensation(self)
    }

    fn modulation_latency_frames(&self) -> usize {
        AudioMixer::<H>::modulation_latency_frames(self)
    }

    fn reset_costs(&self) {
        AudioMixer::<H>::reset_costs(self)
    }

    fn snapshot(&self, name: &str) -> Option<&AudioSnapshot> {
        AudioMixer::<H>::snapshot(self, name)
    }

    fn update_snapshots(&mut self) -> Result<(), AudioError> {
        AudioMixer::<H>::update_snapshots(self)
    }

    #[cfg(feature = "convolution")]
    fn update_impulse_responses(&mut self, resolve: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>) {
        AudioMixer::<H>::update_impulse_responses(self, resolve)
    }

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

    fn buses(&self) -> &[BusInfo] {
        AudioMixer::<H>::buses(self)
    }

    fn vcas(&self) -> &[VcaInfo] {
        AudioMixer::<H>::vcas(self)
    }

    fn bus(&self, id: AudioBusId) -> Option<&BusInfo> {
        AudioMixer::<H>::bus(self, id)
    }

    fn bus_volume(&self, id: AudioBusId) -> Option<f32> {
        AudioMixer::<H>::bus_volume(self, id)
    }

    fn bus_muted(&self, id: AudioBusId) -> Option<bool> {
        AudioMixer::<H>::bus_muted(self, id)
    }

    fn bus_soloed(&self, id: AudioBusId) -> Option<bool> {
        AudioMixer::<H>::bus_soloed(self, id)
    }

    fn bus_paused(&self, id: AudioBusId) -> Option<bool> {
        AudioMixer::<H>::bus_paused(self, id)
    }

    fn find_bus(&self, path: &str) -> Option<AudioBusId> {
        AudioMixer::<H>::find_bus(self, path)
    }

    fn find_vca(&self, name: &str) -> Option<AudioVcaId> {
        AudioMixer::<H>::find_vca(self, name)
    }

    fn vca(&self, id: AudioVcaId) -> Option<&VcaInfo> {
        AudioMixer::<H>::vca(self, id)
    }

    fn vca_volume(&self, id: AudioVcaId) -> Option<f32> {
        AudioMixer::<H>::vca_volume(self, id)
    }

    fn bus_meter(&self, id: AudioBusId) -> Option<BusMeterSnapshot> {
        AudioMixer::<H>::bus_meter(self, id)
    }

    fn bus_hdr(&self, id: AudioBusId) -> Option<BusHdrInspection> {
        AudioMixer::<H>::bus_hdr(self, id)
    }

    fn set_bus_volume(&mut self, bus: AudioBusId, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
        AudioMixer::<H>::set_bus_volume(self, bus, volume, fade)
    }

    fn set_bus_muted(&mut self, bus: AudioBusId, muted: bool) -> Result<(), AudioError> {
        AudioMixer::<H>::set_bus_muted(self, bus, muted)
    }

    fn set_bus_soloed(&mut self, bus: AudioBusId, soloed: bool) -> Result<(), AudioError> {
        AudioMixer::<H>::set_bus_soloed(self, bus, soloed)
    }

    fn set_bus_paused(&mut self, bus: AudioBusId, paused: bool) -> Result<(), AudioError> {
        AudioMixer::<H>::set_bus_paused(self, bus, paused)
    }

    fn set_vca_volume(&mut self, vca: AudioVcaId, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
        AudioMixer::<H>::set_vca_volume(self, vca, volume, fade)
    }

    fn effect(&self, handle: AudioEffect) -> Option<&EffectControl> {
        AudioMixer::<H>::effect(self, handle)
    }

    fn effect_handle(&self, bus: AudioBusId, slot: usize) -> Option<AudioEffect> {
        AudioMixer::<H>::effect_handle(self, bus, slot)
    }

    fn effect_position(&self, handle: AudioEffect) -> Option<usize> {
        AudioMixer::<H>::effect_position(self, handle)
    }

    fn effect_count(&self, bus: AudioBusId) -> Result<usize, AudioError> {
        AudioMixer::<H>::effect_count(self, bus)
    }

    fn effect_kind(&self, handle: AudioEffect) -> Option<AudioEffectKind> {
        AudioMixer::<H>::effect_kind(self, handle)
    }

    fn effect_param(&self, handle: AudioEffect, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        AudioMixer::<H>::effect_param(self, handle, index)
    }

    fn set_effect_param<'a>(
        &mut self,
        handle: AudioEffect,
        index: usize,
        value: impl Into<AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::set_effect_param(self, handle, index, value)
    }

    fn set_effect_bypass(&mut self, handle: AudioEffect, bypass: bool) -> Result<(), AudioError> {
        AudioMixer::<H>::set_effect_bypass(self, handle, bypass)
    }

    fn set_impulse_response(&mut self, handle: AudioEffect, clip: &AudioClip) -> Result<(), AudioError> {
        AudioMixer::<H>::set_impulse_response(self, handle, clip)
    }

    fn effect_cost(&self, handle: AudioEffect) -> Option<CpuCost> {
        AudioMixer::<H>::effect_cost(self, handle)
    }

    fn reset_effect_cost(&self, handle: AudioEffect) -> Result<(), AudioError> {
        AudioMixer::<H>::reset_effect_cost(self, handle)
    }

    fn effect_latency_frames(&self, handle: AudioEffect) -> Option<usize> {
        AudioMixer::<H>::effect_latency_frames(self, handle)
    }

    fn bus_effect_latency_frames(&self, bus: AudioBusId) -> Option<usize> {
        AudioMixer::<H>::bus_effect_latency_frames(self, bus)
    }

    fn sends(&self) -> impl Iterator<Item = &BusSend> {
        AudioMixer::<H>::sends(self)
    }

    fn send_level(&self, source: AudioBusId, target: AudioBusId, tap: AudioSendTap) -> Option<f32> {
        AudioMixer::<H>::send_level(self, source, target, tap)
    }

    fn modulator_handle(&self, bus: AudioBusId, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        AudioMixer::<H>::modulator_handle(self, bus, slot)
    }

    fn modulator(&self, handle: AudioModulation) -> Result<AudioModulator, AudioError> {
        AudioMixer::<H>::modulator(self, handle)
    }

    fn restart_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        AudioMixer::<H>::restart_modulator(self, handle)
    }

    fn release_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        AudioMixer::<H>::release_modulator(self, handle)
    }

    fn schedule_automation(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        AudioMixer::<H>::schedule_automation(self, target, points)
    }

    fn automation_points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        AudioMixer::<H>::automation_points(self, handle)
    }

    fn replace_automation(
        &mut self,
        handle: AudioAutomation,
        points: &[AudioAutomationPoint],
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::replace_automation(self, handle, points)
    }

    fn add_automation_point(&mut self, handle: AudioAutomation, point: AudioAutomationPoint) -> Result<(), AudioError> {
        AudioMixer::<H>::add_automation_point(self, handle, point)
    }

    fn remove_automation_points(
        &mut self,
        handle: AudioAutomation,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        AudioMixer::<H>::remove_automation_points(self, handle, range)
    }

    fn cancel_automation(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        AudioMixer::<H>::cancel_automation(self, handle)
    }
}

#[cfg(test)]
#[path = "../tests/control/internal.rs"]
mod tests;

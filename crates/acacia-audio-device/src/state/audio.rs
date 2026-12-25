//! Script-facing [`Audio`] service resource backed by [`AudioState`].

use std::ops::{Range, RangeInclusive};

use acacia_audio_analysis::EnvelopeOptions;
use acacia_audio_clock::{
    AudioEffect, AudioFade, AudioScheduledTime, AudioSendTap, AudioSessionState, AutomationPoint, ClockAutomationTarget,
};
use acacia_audio_codec::stream::buffers::{StreamBufferOptions, StreamBufferStatus};
use acacia_audio_core::{
    AudioBusId, AudioChannelMixMatrix, AudioClip, AudioError, AudioMemory, AudioSpeakerLayout, AudioVoiceId,
};
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectKind, AudioEffectParameterValue};
use acacia_audio_io::AudioOutputFormat;
use acacia_audio_midi::bank::MidiSampleBank;
use acacia_audio_midi::file::MidiFileTimeline;
use acacia_audio_midi::message::MidiMessage;
use acacia_audio_midi::sampler::{MidiSamplerMonitor, MidiSamplerOptions};
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::backend::AudioBackend;
use acacia_audio_mixer::event::concurrency::ConcurrencySettings;
use acacia_audio_mixer::schema::hdr::HdrConfig;
use acacia_audio_mixer::schema::output::{AmbisonicOrder, AudioObjectConfig, SecondaryOutputConfig};
use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};
use acacia_audio_pcm::push::{AudioPcmStream, AudioPcmStreamOptions};
use acacia_audio_pcm::recording::{AudioRecording, AudioRecordingOptions};
use acacia_audio_pcm::{AudioPcmFormat, AudioPcmOptions, AudioPcmSubscription};
use acacia_audio_source_graph::{AudioSourceGraph, GraphReplacementState, GraphValue};
use acacia_audio_spatial::geometry::{AudioGeometryOcclusion, GeometryOcclusionState};
use acacia_audio_spatial::schema::{AudioDiffractionSettings, AudioReflectSettings};
use acacia_audio_spatial::spatial::cone::AudioCone;
use acacia_audio_spatial::spatial::listeners::{AudioListener, ListenerSelection, ListenerSet};
use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
use acacia_audio_spatial::{AmbisonicOptions, ListenerZoneFilter};
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetch;
use acacia_audio_voice::voice::granular::{GranularMonitor, GranularOptions};
use acacia_audio_voice::voice::modulation::{AudioModulation, Modulator};
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_audio_voice::voice::source::AudioPlaybackState;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use glam::Quat;

use super::AudioState;
use crate::{AudioBanks, AudioMixer, AudioPlayable};

/// Script-facing audio service resource backed by [`AudioState`].
pub struct Audio {
    pub(crate) state: AudioState,
}

impl acacia_ecs::Resource for Audio {}

impl AudioState {
    pub fn of(audio: &Audio) -> &Self {
        &audio.state
    }

    pub fn of_mut(audio: &mut Audio) -> &mut Self {
        &mut audio.state
    }

    pub fn into_audio(self) -> Audio {
        Audio { state: self }
    }

    pub fn from_audio(audio: Audio) -> Self {
        audio.state
    }
}

impl Audio {
    pub fn banks(&self) -> &AudioBanks {
        self.state.banks()
    }

    pub fn memory(&self) -> AudioMemory {
        self.state.memory()
    }

    pub fn web_autoplay_resumed(&self) -> bool {
        self.state.web_autoplay_resumed()
    }

    pub fn play(
        &mut self,
        source: &(impl AudioPlayable + ?Sized),
        options: &AudioPlayOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.state.play(source, options)
    }

    pub fn key_off(&self, voice_id: AudioVoiceId) -> Result<(), AudioError> {
        self.state.key_off(voice_id)
    }

    pub fn stop(&mut self, voice_id: AudioVoiceId, fade: AudioFade) -> Result<(), AudioError> {
        self.state.stop(voice_id, fade)
    }

    pub fn stop_at(&self, voice_id: AudioVoiceId, at: AudioScheduledTime, fade: AudioFade) -> Result<(), AudioError> {
        self.state.stop_at(voice_id, at, fade)
    }

    pub fn pause(&mut self, voice_id: AudioVoiceId) -> Result<(), AudioError> {
        self.state.pause(voice_id)
    }

    pub fn resume(&mut self, voice_id: AudioVoiceId) -> Result<(), AudioError> {
        self.state.resume(voice_id)
    }

    pub fn set_volume(&mut self, voice_id: AudioVoiceId, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
        self.state.set_volume(voice_id, volume, fade)
    }

    pub fn set_playback_rate(&mut self, voice_id: AudioVoiceId, playback_rate: f32) -> Result<(), AudioError> {
        self.state.set_playback_rate(voice_id, playback_rate)
    }

    pub fn set_pan(&mut self, voice_id: AudioVoiceId, pan: f32) -> Result<(), AudioError> {
        self.state.set_pan(voice_id, pan)
    }

    pub fn voice_state(&self, voice_id: AudioVoiceId) -> AudioPlaybackState {
        self.state.voice_state(voice_id)
    }

    pub fn set_placement(&mut self, voice_id: AudioVoiceId, placement: AudioPlacement) -> Result<(), AudioError> {
        self.state.set_placement(voice_id, placement)
    }

    pub fn voice_volume(&self, voice_id: AudioVoiceId) -> Option<f32> {
        self.state.voice_volume(voice_id)
    }

    pub fn voice_playback_rate(&self, voice_id: AudioVoiceId) -> Option<f32> {
        self.state.voice_playback_rate(voice_id)
    }

    pub fn voice_pan(&self, voice_id: AudioVoiceId) -> Option<f32> {
        self.state.voice_pan(voice_id)
    }

    pub fn voice_monitor(&self, voice: AudioVoiceId) -> Option<AudioVoiceMonitor> {
        self.state.voice_monitor(voice)
    }

    pub fn master_volume(&self) -> f32 {
        self.state.master_volume()
    }

    pub fn set_master_volume(&mut self, volume: f32) -> Result<(), AudioError> {
        self.state.set_master_volume(volume)
    }

    pub fn paused(&self) -> bool {
        self.state.paused()
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<(), AudioError> {
        self.state.set_paused(paused)
    }

    pub fn speed_of_sound(&self) -> f32 {
        self.state.speed_of_sound()
    }

    pub fn set_speed_of_sound(&mut self, speed: f32) -> Result<(), AudioError> {
        self.state.set_speed_of_sound(speed)
    }

    pub fn seek(&mut self, voice_id: AudioVoiceId, seconds: f32) -> Result<(), AudioError> {
        self.state.seek(voice_id, seconds)
    }

    pub fn set_loop_region(&mut self, voice_id: AudioVoiceId, region: Option<Range<u64>>) -> Result<(), AudioError> {
        self.state.set_loop_region(voice_id, region)
    }

    pub fn set_looping(&mut self, voice_id: AudioVoiceId, looping: bool) -> Result<(), AudioError> {
        self.state.set_looping(voice_id, looping)
    }

    pub fn voice_looping(&self, voice_id: AudioVoiceId) -> bool {
        self.state.voice_looping(voice_id)
    }

    pub fn voice_loop_region(&self, voice_id: AudioVoiceId) -> Option<Range<u64>> {
        self.state.voice_loop_region(voice_id)
    }

    pub fn play_soundfield(
        &mut self,
        clip: &AudioClip,
        order: AmbisonicOrder,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.state.play_soundfield(clip, order, options)
    }

    pub fn rotate_soundfield(
        &mut self,
        voice: AudioVoiceId,
        order: AmbisonicOrder,
        rotation: Quat,
    ) -> Result<(), AudioError> {
        self.state.rotate_soundfield(voice, order, rotation)
    }

    pub fn set_default_spatializer(&mut self, name: Option<&str>) -> Result<(), AudioError> {
        self.state.set_default_spatializer(name)
    }

    pub fn listeners(&self) -> ListenerSet {
        self.state.listeners()
    }

    pub fn get_listener(&self, index: usize) -> Result<Option<AudioListener>, AudioError> {
        self.state.listener(index)
    }

    pub fn set_listener(&self, index: usize, listener: Option<AudioListener>) -> Result<(), AudioError> {
        self.state.set_listener(index, listener)
    }

    pub fn listener_zone_filter(&self, index: usize) -> Result<ListenerZoneFilter, AudioError> {
        self.state.listener_zone_filter(index)
    }

    pub fn set_listener_zone_filter(&self, index: usize, filter: ListenerZoneFilter) -> Result<(), AudioError> {
        self.state.set_listener_zone_filter(index, filter)
    }

    pub fn voice_listeners(&self, voice: AudioVoiceId) -> Result<ListenerSelection, AudioError> {
        self.state.voice_listeners(voice)
    }

    pub fn set_voice_listeners(&self, voice_id: AudioVoiceId, selection: ListenerSelection) -> Result<(), AudioError> {
        self.state.set_voice_listeners(voice_id, selection)
    }

    pub fn voice_listener_occlusion(
        &self,
        voice_id: AudioVoiceId,
        listener: usize,
    ) -> Result<Option<AudioOcclusion>, AudioError> {
        self.state.voice_listener_occlusion(voice_id, listener)
    }

    pub fn set_listener_occlusion(
        &self,
        voice_id: AudioVoiceId,
        listener: usize,
        occlusion: Option<AudioOcclusion>,
    ) -> Result<(), AudioError> {
        self.state.set_listener_occlusion(voice_id, listener, occlusion)
    }

    pub fn set_cone(&self, voice_id: AudioVoiceId, cone: Option<AudioCone>) -> Result<(), AudioError> {
        self.state.set_cone(voice_id, cone)
    }

    pub fn set_occlusion(&self, voice_id: AudioVoiceId, occlusion: AudioOcclusion) -> Result<(), AudioError> {
        self.state.set_occlusion(voice_id, occlusion)
    }

    pub fn diffraction_settings(&self) -> &AudioDiffractionSettings {
        self.state.diffraction_settings()
    }

    pub fn set_diffraction_settings(&mut self, settings: AudioDiffractionSettings) -> Result<(), AudioError> {
        self.state.set_diffraction_settings(settings)
    }

    pub fn reflection_settings(&self) -> &AudioReflectSettings {
        self.state.reflection_settings()
    }

    pub fn set_reflection_settings(&mut self, settings: AudioReflectSettings) -> Result<(), AudioError> {
        self.state.set_reflection_settings(settings)
    }

    pub fn voice_reverb_level(&self, voice: AudioVoiceId) -> Result<f32, AudioError> {
        self.state.voice_reverb_level(voice)
    }

    pub fn set_reverb_level(&mut self, voice: AudioVoiceId, level: f32) -> Result<(), AudioError> {
        self.state.set_reverb_level(voice, level)
    }

    pub fn voice_geometry_occlusion(&self, voice: AudioVoiceId) -> Result<Option<GeometryOcclusionState>, AudioError> {
        self.state.voice_geometry_occlusion(voice)
    }

    pub fn set_geometry_occlusion(
        &mut self,
        voice: AudioVoiceId,
        options: Option<AudioGeometryOcclusion>,
    ) -> Result<(), AudioError> {
        self.state.set_geometry_occlusion(voice, options)
    }

    pub fn voice_ambisonic_options(&self, voice: AudioVoiceId) -> Result<Option<AmbisonicOptions>, AudioError> {
        self.state.voice_ambisonic_options(voice)
    }

    pub fn set_ambisonic_rotation(&self, voice: AudioVoiceId, rotation: Quat) -> Result<(), AudioError> {
        self.state.set_ambisonic_rotation(voice, rotation)
    }

    pub fn voice_mix_matrix(&self, voice: AudioVoiceId) -> Result<Option<&AudioChannelMixMatrix>, AudioError> {
        self.state.voice_mix_matrix(voice)
    }

    pub fn set_voice_mix_matrix(
        &mut self,
        voice_id: AudioVoiceId,
        matrix: Option<&AudioChannelMixMatrix>,
    ) -> Result<(), AudioError> {
        self.state.set_voice_mix_matrix(voice_id, matrix)
    }

    pub fn set_send(
        &mut self,
        voice: AudioVoiceId,
        target: AudioBusId,
        level: f32,
        tap: AudioSendTap,
    ) -> Result<(), AudioError> {
        self.state.set_send(voice, target, level, tap)
    }

    pub fn send_level(&self, voice: AudioVoiceId, target: AudioBusId, tap: AudioSendTap) -> Result<f32, AudioError> {
        self.state.send_level(voice, target, tap)
    }

    pub fn remove_send(
        &mut self,
        voice: AudioVoiceId,
        target: AudioBusId,
        tap: AudioSendTap,
    ) -> Result<(), AudioError> {
        self.state.remove_send(voice, target, tap)
    }

    pub fn set_bus_hdr(&mut self, bus: AudioBusId, config: Option<HdrConfig>) -> Result<(), AudioError> {
        self.state.set_bus_hdr(bus, config)
    }

    pub fn configure_concurrency(&mut self, name: &str, settings: ConcurrencySettings) -> Result<(), AudioError> {
        self.state.configure_concurrency(name, settings)
    }

    pub fn get_concurrency(&self, name: &str) -> Option<ConcurrencySettings> {
        self.state.get_concurrency(name)
    }

    pub fn remove_concurrency(&mut self, name: &str) -> Result<(), AudioError> {
        self.state.remove_concurrency(name)
    }

    pub fn stream_buffers(&self) -> StreamBufferOptions {
        self.state.stream_buffers()
    }

    pub fn set_stream_buffers(&mut self, options: StreamBufferOptions) -> Result<(), AudioError> {
        self.state.set_stream_buffers(options)
    }

    pub fn stream_buffer_status(&self) -> StreamBufferStatus {
        self.state.stream_buffer_status()
    }

    pub fn play_pcm_stream(&mut self, options: AudioPcmStreamOptions) -> Result<AudioPcmStream, AudioError> {
        self.state.play_pcm_stream(options)
    }

    pub fn subscribe_pcm(
        &mut self,
        voice: AudioVoiceId,
        options: AudioPcmOptions,
    ) -> Result<AudioPcmSubscription, AudioError> {
        self.state.subscribe_pcm(voice, options)
    }

    pub fn start_voice_recording(
        &mut self,
        voice: AudioVoiceId,
        options: AudioRecordingOptions,
    ) -> Result<AudioRecording, AudioError> {
        self.state.start_voice_recording(voice, options)
    }

    pub fn prefetch_stream(&self, clip: &AudioClip) -> Result<AudioStreamPrefetch, AudioError> {
        self.state.prefetch_stream(clip)
    }

    pub fn set_language(&mut self, language: &str) -> Result<(), AudioError> {
        self.state.set_language(language)
    }

    pub fn language(&self) -> Option<String> {
        self.state.language()
    }

    pub fn session_state(&self) -> AudioSessionState {
        self.state.session_state()
    }

    pub fn session_error(&self) -> Option<String> {
        self.state.session_error()
    }

    pub fn resume_session(&self) -> Result<(), AudioError> {
        self.state.resume_session()
    }

    pub fn output_mode(&self) -> Option<AudioOutputMode> {
        self.state.output_mode()
    }

    pub fn set_output_mode(&mut self, mode: AudioOutputMode) -> Result<(), AudioError> {
        self.state.set_output_mode(mode)
    }

    pub fn output_mode_pending(&self) -> bool {
        self.state.output_mode_pending()
    }

    pub fn render(&self, frames: usize) -> Result<Vec<f32>, AudioError> {
        self.state.render(frames)
    }

    pub fn mix_layout(&self) -> Option<AudioSpeakerLayout> {
        self.state.mix_layout()
    }

    pub fn mix_format(&self) -> Option<AudioPcmFormat> {
        self.state.mix_format()
    }

    pub fn output_format(&self) -> Option<&AudioOutputFormat> {
        self.state.output_format()
    }

    pub fn switch_output_device(
        &mut self,
        device: Option<&str>,
        backend: Option<AudioBackend>,
    ) -> Result<(), AudioError> {
        self.state.switch_output_device(device, backend)
    }

    pub fn output_device_selection_supported(&self) -> bool {
        self.state.output_device_selection_supported()
    }

    pub fn output_error(&self) -> Option<&str> {
        self.state.output_error()
    }

    pub fn open_secondary_output(
        &mut self,
        mixer: &mut AudioMixer,
        config: &SecondaryOutputConfig,
    ) -> Result<(), AudioError> {
        self.state.open_secondary_output(mixer, config)
    }

    pub fn close_secondary_output(&mut self, name: &str) -> bool {
        self.state.close_secondary_output(name)
    }

    pub fn set_secondary_output_volume(&mut self, name: &str, volume_db: f32) -> Result<(), AudioError> {
        self.state.set_secondary_output_volume(name, volume_db)
    }

    pub fn start_haptic_bus(
        &mut self,
        mixer: &mut AudioMixer,
        bus: &str,
        device: u32,
        low_gain: f32,
        high_gain: f32,
        envelope: &EnvelopeOptions,
    ) -> Result<(), AudioError> {
        self.state
            .start_haptic_bus(mixer, bus, device, low_gain, high_gain, envelope)
    }

    pub fn stop_haptic_bus(&mut self, mixer: &mut AudioMixer, bus: &str) -> Result<bool, AudioError> {
        self.state.stop_haptic_bus(mixer, bus)
    }

    pub fn set_audio_objects(&mut self, mixer: &AudioMixer, config: &AudioObjectConfig) -> Result<(), AudioError> {
        self.state.set_audio_objects(mixer, config)
    }

    pub fn clear_audio_objects(&mut self) {
        self.state.clear_audio_objects()
    }

    pub fn modulation_latency_frames(&self) -> usize {
        self.state.modulation_latency_frames()
    }

    pub fn modulator_handle(&self, voice: AudioVoiceId, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        self.state.modulator_handle(voice, slot)
    }

    pub fn modulator(&self, handle: AudioModulation) -> Result<Modulator, AudioError> {
        self.state.modulator(handle)
    }

    pub fn remove_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.state.remove_modulator(handle)
    }

    pub fn restart_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.state.restart_modulator(handle)
    }

    pub fn release_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.state.release_modulator(handle)
    }

    pub fn set_modulator(
        &mut self,
        voice: AudioVoiceId,
        slot: usize,
        modulator: Option<Modulator>,
    ) -> Result<Option<AudioModulation>, AudioError> {
        self.state.set_modulator(voice, slot, modulator)
    }

    pub fn schedule_automation(
        &mut self,
        target: ClockAutomationTarget,
        points: &[AutomationPoint],
    ) -> Result<acacia_audio_clock::AutomationHandle, AudioError> {
        self.state.schedule_automation(target, points)
    }

    pub fn automation_points(
        &self,
        handle: acacia_audio_clock::AutomationHandle,
    ) -> Result<&[AutomationPoint], AudioError> {
        self.state.automation_points(handle)
    }

    pub fn replace_automation(
        &mut self,
        handle: acacia_audio_clock::AutomationHandle,
        points: &[AutomationPoint],
    ) -> Result<(), AudioError> {
        self.state.replace_automation(handle, points)
    }

    pub fn add_automation_point(
        &mut self,
        handle: acacia_audio_clock::AutomationHandle,
        point: AutomationPoint,
    ) -> Result<(), AudioError> {
        self.state.add_automation_point(handle, point)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: acacia_audio_clock::AutomationHandle,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        self.state.remove_automation_points(handle, range)
    }

    pub fn cancel_automation(&mut self, handle: acacia_audio_clock::AutomationHandle) -> Result<(), AudioError> {
        self.state.cancel_automation(handle)
    }

    pub fn effect_handle(&self, voice: AudioVoiceId, slot: usize) -> Option<AudioEffect> {
        self.state.effect_handle(voice, slot)
    }

    pub fn effect_position(&self, handle: AudioEffect) -> Option<usize> {
        self.state.effect_position(handle)
    }

    pub fn move_effect(&mut self, handle: AudioEffect, position: usize) -> Result<(), AudioError> {
        self.state.move_effect(handle, position)
    }

    pub fn effect_count(&self, voice: AudioVoiceId) -> Result<usize, AudioError> {
        self.state.effect_count(voice)
    }

    pub fn effect_kind(&self, handle: AudioEffect) -> Option<AudioEffectKind> {
        self.state.effect_kind(handle)
    }

    pub fn effect_param(&self, handle: AudioEffect, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        self.state.effect_param(handle, index)
    }

    /// Add a built-in effect of `kind` at its default settings; set its
    /// parameters by index with that kind's `Audio*Param` enum.
    pub fn add_effect(&mut self, voice: AudioVoiceId, kind: AudioEffectKind) -> Result<AudioEffect, AudioError> {
        self.state.add_effect(voice, &AudioEffectConfig::for_kind(kind)?)
    }

    pub fn remove_effect(&mut self, handle: AudioEffect) -> Result<(), AudioError> {
        self.state.remove_effect(handle)
    }

    pub fn set_effect_param<'a>(
        &mut self,
        handle: AudioEffect,
        index: usize,
        value: impl Into<AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError> {
        self.state.set_effect_param(handle, index, value)
    }

    pub fn set_effect_sidechain(&mut self, handle: AudioEffect, key: Option<AudioBusId>) -> Result<(), AudioError> {
        self.state.set_effect_sidechain(handle, key)
    }

    pub fn set_effect_bypass(&mut self, handle: AudioEffect, bypass: bool) -> Result<(), AudioError> {
        self.state.set_effect_bypass(handle, bypass)
    }

    pub fn set_impulse_response(&mut self, handle: AudioEffect, clip: &AudioClip) -> Result<(), AudioError> {
        self.state.set_impulse_response(handle, clip)
    }

    pub fn apply_preset(&mut self, voice: AudioVoiceId, preset: &AudioPreset) -> Result<(), AudioError> {
        self.state.apply_preset(voice, preset)
    }

    pub fn play_oscillator(
        &mut self,
        oscillator: AudioOscillatorOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.state.play_oscillator(oscillator, options)
    }

    pub fn oscillator(&self, voice: AudioVoiceId) -> Result<AudioOscillatorOptions, AudioError> {
        self.state.oscillator(voice)
    }

    pub fn set_oscillator(
        &mut self,
        voice_id: AudioVoiceId,
        oscillator: AudioOscillatorOptions,
    ) -> Result<(), AudioError> {
        self.state.set_oscillator(voice_id, oscillator)
    }

    pub fn reset_oscillator_phase(&mut self, voice_id: AudioVoiceId, phase: f64) -> Result<(), AudioError> {
        self.state.reset_oscillator_phase(voice_id, phase)
    }

    pub fn play_granular(
        &mut self,
        clip: &AudioClip,
        granular: GranularOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.state.play_granular(clip, granular, options)
    }

    pub fn granular(&self, voice: AudioVoiceId) -> Result<GranularOptions, AudioError> {
        self.state.granular(voice)
    }

    pub fn granular_monitor(&self, voice: AudioVoiceId) -> Result<GranularMonitor, AudioError> {
        self.state.granular_monitor(voice)
    }

    pub fn set_granular(&mut self, voice_id: AudioVoiceId, options: GranularOptions) -> Result<(), AudioError> {
        self.state.set_granular(voice_id, options)
    }

    pub fn seek_granular(
        &self,
        voice_id: AudioVoiceId,
        seconds: f64,
        interpolation_seconds: f32,
    ) -> Result<(), AudioError> {
        self.state.seek_granular(voice_id, seconds, interpolation_seconds)
    }

    pub fn play_midi(
        &mut self,
        bank: &MidiSampleBank,
        timeline: Option<&MidiFileTimeline>,
        sampler: MidiSamplerOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.state.play_midi(bank, timeline, sampler, options)
    }

    pub fn midi_sampler(&self, voice: AudioVoiceId) -> Result<MidiSamplerOptions, AudioError> {
        self.state.midi_sampler(voice)
    }

    pub fn midi_sampler_monitor(&self, voice: AudioVoiceId) -> Result<MidiSamplerMonitor, AudioError> {
        self.state.midi_sampler_monitor(voice)
    }

    pub fn send_midi(
        &self,
        voice_id: AudioVoiceId,
        message: MidiMessage,
        at: impl Into<AudioScheduledTime>,
    ) -> Result<(), AudioError> {
        self.state.send_midi(voice_id, message, at)
    }

    pub fn clear_midi_messages(&self, voice_id: AudioVoiceId) -> Result<(), AudioError> {
        self.state.clear_midi_messages(voice_id)
    }

    pub fn seek_midi(&self, voice_id: AudioVoiceId, frame: u64) -> Result<(), AudioError> {
        self.state.seek_midi(voice_id, frame)
    }

    pub fn set_midi_looping(&mut self, voice_id: AudioVoiceId, looping: bool) -> Result<(), AudioError> {
        self.state.set_midi_looping(voice_id, looping)
    }

    pub fn set_tempo(&mut self, voice: AudioVoiceId, tempo: f32) -> Result<(), AudioError> {
        self.state.set_tempo(voice, tempo)
    }

    pub fn set_transpose_semitones(&mut self, voice: AudioVoiceId, transpose_semitones: f32) -> Result<(), AudioError> {
        self.state.set_transpose_semitones(voice, transpose_semitones)
    }

    pub fn time_stretch_lookahead_frames(&self, voice: AudioVoiceId) -> Result<u32, AudioError> {
        self.state.time_stretch_lookahead_frames(voice)
    }

    pub fn time_stretch(&self, voice: AudioVoiceId) -> Result<AudioTimeStretchOptions, AudioError> {
        self.state.time_stretch(voice)
    }

    pub fn set_time_stretch(
        &mut self,
        voice_id: AudioVoiceId,
        options: AudioTimeStretchOptions,
    ) -> Result<(), AudioError> {
        self.state.set_time_stretch(voice_id, options)
    }

    pub fn set_tape_speed(&mut self, voice_id: AudioVoiceId, speed: f32, ramp: AudioFade) -> Result<(), AudioError> {
        self.state.set_tape_speed(voice_id, speed, ramp)
    }

    pub fn tape_speed(&self, voice_id: AudioVoiceId) -> Result<f32, AudioError> {
        self.state.tape_speed(voice_id)
    }

    pub fn replace_graph(
        &mut self,
        voice: AudioVoiceId,
        graph: &AudioSourceGraph,
        at: u64,
        fade: AudioFade,
    ) -> Result<(), AudioError> {
        self.state.replace_graph(voice, graph, at, fade)
    }

    pub fn graph_replacement_state(&self, voice: AudioVoiceId) -> Result<GraphReplacementState, AudioError> {
        self.state.graph_replacement_state(voice)
    }

    pub fn set_graph_value(
        &mut self,
        voice: AudioVoiceId,
        name: &str,
        value: GraphValue,
        at: u64,
    ) -> Result<(), AudioError> {
        self.state.set_graph_value(voice, name, value, at)
    }

    pub fn trigger_graph(&mut self, voice: AudioVoiceId, name: &str, at: u64) -> Result<(), AudioError> {
        self.state.trigger_graph(voice, name, at)
    }
}

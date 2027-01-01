//! Script-facing [`Audio`] service resource backed by [`AudioState`].

use acacia_audio_analysis::AudioEnvelopeOptions;
use acacia_audio_clock::AudioSessionState;
use acacia_audio_codec::stream::buffers::{AudioStreamBufferOptions, AudioStreamBufferStatus};
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioSpeakerLayout};
use acacia_audio_io::AudioOutputFormat;
use acacia_audio_midi::bank::MidiSampleBank;
use acacia_audio_midi::file::MidiFileTimeline;
use acacia_audio_midi::sampler::MidiSamplerOptions;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::backend::AudioBackend;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
use acacia_audio_mixer::schema::output::{AmbisonicOrder, AudioObjectConfig, SecondaryOutputConfig};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::AudioPcmFormat;
use acacia_audio_pcm::push::{AudioPcmStream, AudioPcmStreamOptions};
use acacia_audio_spatial::AudioSpatializer;
use acacia_audio_spatial::ListenerZoneFilter;
use acacia_audio_spatial::schema::{AudioDiffractionSettings, AudioReflectSettings};
use acacia_audio_spatial::spatial::listeners::{AudioListener, MAX_LISTENERS};
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetch;
use acacia_audio_voice::voice::granular::AudioGranularOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

use super::AudioState;
use crate::handles::AudioVoice;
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
    /// Listener slots a world has.
    pub const MAX_LISTENERS: usize = acacia_audio_spatial::spatial::listeners::MAX_LISTENERS;

    /// Reverb buses the zones of a world may send to at once.
    pub const MAX_REVERB_BUSES: usize = acacia_audio_spatial::reverb_send::MAX_REVERB_BUSES;

    /// The time of the audio clock in seconds, which stands still while
    /// paused.
    pub fn dsp_time(&self) -> f64 {
        self.state.clock_handle().current_seconds()
    }

    /// The voices kept as objects and folded by the last update.
    pub fn audio_object_counts(&self) -> (u32, u32) {
        (
            self.state.audio_objects().len() as u32,
            self.state.folded_audio_objects().count() as u32,
        )
    }

    pub fn banks(&self) -> &AudioBanks {
        self.state.banks()
    }

    pub fn memory(&self) -> AudioMemory {
        self.state.memory()
    }

    pub fn web_autoplay_resumed(&self) -> bool {
        self.state.web_autoplay_resumed()
    }

    /// Play a clip or source graph and return its voice.
    pub fn play(
        &mut self,
        source: &(impl AudioPlayable + ?Sized),
        options: &AudioPlayOptions,
    ) -> Result<AudioVoice, AudioError> {
        self.state.play(source, options).map(AudioVoice::of)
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

    /// Play an ambisonic clip of `order` as a soundfield and return its voice.
    pub fn play_soundfield(
        &mut self,
        clip: &AudioClip,
        order: AmbisonicOrder,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoice, AudioError> {
        self.state.play_soundfield(clip, order, options).map(AudioVoice::of)
    }

    pub fn set_default_spatializer(&mut self, spatializer: Option<&AudioSpatializer>) -> Result<(), AudioError> {
        self.state.set_default_spatializer(spatializer)
    }

    /// Every listener slot in order; an empty one is `None`.
    pub fn listeners(&self) -> [Option<AudioListener>; MAX_LISTENERS] {
        let listeners = self.state.listeners();
        std::array::from_fn(|index| listeners.get(index).copied())
    }

    pub fn get_listener(&self, index: usize) -> Result<Option<AudioListener>, AudioError> {
        self.state.listener(index)
    }

    pub fn set_listener(&self, index: usize, listener: Option<AudioListener>) -> Result<(), AudioError> {
        self.state.set_listener(index, listener)
    }

    pub fn get_listener_zone_filter(&self, index: usize) -> Result<ListenerZoneFilter, AudioError> {
        self.state.get_listener_zone_filter(index)
    }

    pub fn set_listener_zone_filter(&self, index: usize, filter: ListenerZoneFilter) -> Result<(), AudioError> {
        self.state.set_listener_zone_filter(index, filter)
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

    pub fn configure_concurrency(&mut self, name: &str, settings: AudioConcurrencySettings) -> Result<(), AudioError> {
        self.state.configure_concurrency(name, settings)
    }

    pub fn get_concurrency(&self, name: &str) -> Option<AudioConcurrencySettings> {
        self.state.get_concurrency(name)
    }

    pub fn remove_concurrency(&mut self, name: &str) -> Result<(), AudioError> {
        self.state.remove_concurrency(name)
    }

    pub fn stream_buffers(&self) -> AudioStreamBufferOptions {
        self.state.stream_buffers()
    }

    pub fn set_stream_buffers(&mut self, options: AudioStreamBufferOptions) -> Result<(), AudioError> {
        self.state.set_stream_buffers(options)
    }

    pub fn stream_buffer_status(&self) -> AudioStreamBufferStatus {
        self.state.stream_buffer_status()
    }

    pub fn play_pcm_stream(&mut self, options: AudioPcmStreamOptions) -> Result<AudioPcmStream, AudioError> {
        self.state.play_pcm_stream(options)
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
        envelope: &AudioEnvelopeOptions,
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

    /// Play a synthesized waveform and return its voice.
    pub fn play_oscillator(
        &mut self,
        oscillator: AudioOscillatorOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoice, AudioError> {
        self.state.play_oscillator(oscillator, options).map(AudioVoice::of)
    }

    /// Play grains of `clip` and return the voice.
    pub fn play_granular(
        &mut self,
        clip: &AudioClip,
        granular: AudioGranularOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoice, AudioError> {
        self.state.play_granular(clip, granular, options).map(AudioVoice::of)
    }

    /// Play a MIDI sampler, with a file when `timeline` names one, and return its
    /// voice.
    pub fn play_midi(
        &mut self,
        bank: &MidiSampleBank,
        timeline: Option<&MidiFileTimeline>,
        sampler: MidiSamplerOptions,
        options: &AudioPlayOptions,
    ) -> Result<AudioVoice, AudioError> {
        self.state
            .play_midi(bank, timeline, sampler, options)
            .map(AudioVoice::of)
    }
}

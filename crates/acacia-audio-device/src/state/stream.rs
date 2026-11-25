use acacia_audio_mixer::channels::soundfield::PreparedAmbisonicControlInternal;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::stream::diagnostics::AudioDiagnosticsInternal;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;
use acacia_audio_mixer::voice::pool::VoicePoolInternal;
use acacia_audio_spatial::ListenerSelectionInternal;
use glam::Vec3;

use super::play::validate_non_negative;
use super::{AudioState, TrackedVoice};
use acacia_audio_clock::Fade;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_mixer::command::{AudioCommand, VoiceStart};
use acacia_audio_mixer::state::validate_render_format;
use acacia_audio_mixer::voice::monitor::{PlaybackState, VoiceMonitor};
use acacia_audio_mixer::voice::scoring::VirtualVoice;
use acacia_audio_mixer::voice::source::VoiceState;
use acacia_audio_mixer::voice::stream::StreamingVoiceConsumer;
use acacia_audio_mixer::voice::stream::StreamingVoiceProducer;
use acacia_audio_pcm::AudioPcmFormat;
use acacia_audio_pcm::push::{
    AudioPcmStreamBackend, AudioPcmStreamCompletion, AudioPcmStreamCompletionState,
    AudioPcmStreamPlaybackState,
};
test_access! {

/// How a live stream starts.
pub(crate) struct StreamPlay {
#[cfg(feature="test-support")]
    pub ambisonic: Option<acacia_audio_spatial::AmbisonicOptions>,
#[cfg(not(feature="test-support"))]
    pub(crate) ambisonic: Option<acacia_audio_spatial::AmbisonicOptions>,
#[cfg(feature="test-support")]
    pub retiring: Option<VoiceId>,
#[cfg(not(feature="test-support"))]
    pub(crate) retiring: Option<VoiceId>,
#[cfg(feature="test-support")]
    pub concurrency: acacia_audio_core::ConcurrencyOptions,
#[cfg(not(feature="test-support"))]
    pub(crate) concurrency: acacia_audio_core::ConcurrencyOptions,
#[cfg(feature="test-support")]
    pub bus: BusId,
#[cfg(not(feature="test-support"))]
    pub(crate) bus: BusId,
#[cfg(feature="test-support")]
    pub volume: f32,
#[cfg(not(feature="test-support"))]
    pub(crate) volume: f32,
#[cfg(feature="test-support")]
    pub priority: u8,
#[cfg(not(feature="test-support"))]
    pub(crate) priority: u8,
#[cfg(feature="test-support")]
    pub fade_in: Fade,
#[cfg(not(feature="test-support"))]
    pub(crate) fade_in: Fade,
}

#[derive(Debug)]
struct PcmStreamBackend {
    producer: StreamingVoiceProducer,
    voice: VoiceId,
    completion: AudioPcmStreamCompletion,
}

#[derive(Debug)]
struct VoicePcmStreamCompletion(VoiceMonitor);

impl AudioPcmStreamCompletionState for VoicePcmStreamCompletion {
    fn voice_finished(&self) -> bool {
        self.0.read().state.is_terminal()
    }

    fn stopped(&self) -> bool {
        self.0.read().state == PlaybackState::Stopped
    }

    fn playback_state(&self) -> AudioPcmStreamPlaybackState {
        match self.0.read().state {
            PlaybackState::Pending => AudioPcmStreamPlaybackState::Pending,
            PlaybackState::Scheduled => AudioPcmStreamPlaybackState::Scheduled,
            PlaybackState::Playing => AudioPcmStreamPlaybackState::Playing,
            PlaybackState::Paused => AudioPcmStreamPlaybackState::Paused,
            PlaybackState::Stopping => AudioPcmStreamPlaybackState::Stopping,
            PlaybackState::Finished => AudioPcmStreamPlaybackState::Finished,
            PlaybackState::Stopped => AudioPcmStreamPlaybackState::Stopped,
            PlaybackState::Rejected => AudioPcmStreamPlaybackState::Rejected,
            PlaybackState::Evicted => AudioPcmStreamPlaybackState::Evicted,
            PlaybackState::Virtualized => AudioPcmStreamPlaybackState::Virtualized,
        }
    }

    fn position_seconds(&self) -> f64 {
        self.0.position_seconds()
    }
}

impl AudioPcmStreamBackend for PcmStreamBackend {
    fn voice(&self) -> VoiceId {
        self.voice
    }

    fn format(&self) -> AudioPcmFormat {
        AudioPcmFormat {
            sample_rate: self.producer.sample_rate(),
            channels: self.producer.channels(),
        }
    }

    fn capacity_frames(&self) -> usize {
        self.producer.capacity_frames()
    }

    fn buffered_frames(&self) -> usize {
        self.producer.buffered_frames()
    }

    fn underrun_frames(&self) -> u64 {
        self.producer.underrun_frames()
    }

    fn generation(&self) -> u64 {
        self.producer.generation()
    }

    fn cursor(&self) -> Option<acacia_audio_capture_api::StreamingVoiceCursor> {
        self.producer.cursor()
    }

    fn completion(&self) -> AudioPcmStreamCompletion {
        self.completion.clone()
    }

    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        self.producer.write_interleaved(samples)
    }

    fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError> {
        self.producer.try_resize_buffer(capacity_frames)
    }

    fn flush(&mut self) -> u64 {
        self.producer.flush()
    }

    fn finish(&mut self) {
        self.producer.finish();
    }
}
}

impl AudioState {
    pub fn stream_buffers(&self) -> acacia_audio_codec::stream::buffers::StreamBufferOptions {
        acacia_audio_codec::stream::buffers::StreamBufferOptions {
            ring_ms: self.runtime_config.stream_ring_ms,
            decode_frames: self.runtime_config.stream_decode_frames,
            read_chunk_bytes: self.runtime_config.stream_read_chunk_bytes,
            refill_percent: self.runtime_config.stream_refill_percent,
            prebuffer_percent: self.runtime_config.stream_prebuffer_percent,
        }
    }

    /// Change encoded clip buffering without seeking or discarding unread PCM.
    /// Replacement storage is prepared before admission. Shrinks can remain
    /// pending until unread frames drain; external PCM writers are independent.
    pub fn set_stream_buffers(
        &mut self,
        options: acacia_audio_codec::stream::buffers::StreamBufferOptions,
    ) -> Result<(), AudioError> {
        options.validate()?;
        if let Some(driver) = &self.streams {
            driver.configure_buffers(options)?;
        }
        self.runtime_config.stream_ring_ms = options.ring_ms;
        self.runtime_config.stream_decode_frames = options.decode_frames;
        self.runtime_config.stream_read_chunk_bytes = options.read_chunk_bytes;
        self.runtime_config.stream_refill_percent = options.refill_percent;
        self.runtime_config.stream_prebuffer_percent = options.prebuffer_percent;
        Ok(())
    }

    pub fn stream_buffer_status(&self) -> acacia_audio_codec::stream::buffers::StreamBufferStatus {
        self.diagnostics.stream_buffers()
    }

    pub fn play_pcm_stream(
        &mut self,
        options: acacia_audio_pcm::push::AudioPcmStreamOptions,
    ) -> Result<acacia_audio_pcm::push::AudioPcmStream, AudioError> {
        options.validate()?;
        validate_render_format(
            options.sample_rate,
            options.channels,
            self.clock.sample_rate(),
        )?;
        acacia_audio_mixer::mixer::topology::GraphLayout::with_config(
            &self.runtime_config,
            |layout| {
                layout
                    .index(options.bus)
                    .map(|_| ())
                    .ok_or_else(|| AudioError::InvalidBus(options.bus.0.to_string()))
            },
        )?;
        let (producer, consumer) = acacia_audio_mixer::voice::stream::streaming_voice_with_drift(
            options.sample_rate,
            options.channels,
            options.latency_ms,
            None,
            Some(&self.memory()),
        )?;
        let (voice, monitor) = self.play_stream(
            consumer,
            StreamPlay {
                ambisonic: options.ambisonic,
                retiring: None,
                concurrency: options.concurrency,
                bus: options.bus,
                volume: options.volume,
                priority: options.priority,
                fade_in: options.fade_in,
            },
        )?;
        let completion = AudioPcmStreamCompletion::new(VoicePcmStreamCompletion(monitor.clone()));
        Ok(acacia_audio_pcm::push::AudioPcmStream::from_backend(
            PcmStreamBackend {
                producer,
                voice,
                completion,
            },
        ))
    }
    test_access! {

        /// Play a live stream at its own rate and width; the mixer converts it
        /// for the bus. The voice is tracked like a clip's, so its state, volume,
        /// pan, and stop work the same. It ends when the producer finishes and
        /// has no clip to seek or loop.
        pub(crate) fn play_stream(
            &mut self,
            stream: StreamingVoiceConsumer,
            play: StreamPlay,
        ) -> Result<(VoiceId, VoiceMonitor), AudioError> {
            play.concurrency.validate()?;
            self.reconcile_voices();
            let storage = self.tracked_voices.prepare_growth(1, &self.memory())?;
            let format = stream.monitor();
            validate_render_format(
                format.sample_rate(),
                format.channels(),
                self.clock.sample_rate(),
            )
            .inspect_err(|_| self.diagnostics.reject_voice())?;
            validate_non_negative(play.volume, "volume")?;
            let ambisonic = self.prepare_ambisonic(play.ambisonic, stream.monitor().channels())?;
            let resample_history = acacia_audio_core::PreparedResampleHistory::new(
                stream.monitor().channels(),
                &self.memory(),
            )?;
            let default_mix_matrix = self.default_mix_matrix(
                &acacia_audio_core::SpeakerLayout::for_channels(stream.monitor().channels())
                    .expect("validated stream channels"),
            )?;
            let voice = VirtualVoice {
                id: VoiceId(0),
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
                volume: play.volume,
                playback_rate: 1.0,
                pan: 0.0,
                priority: play.priority,
                protected: play.concurrency.protected,
                min_distance: 1.0,
                max_distance: 100.0,
                attenuation_model: acacia_audio_spatial::spatial::PreparedAttenuation::copy(
                    &acacia_audio_spatial::spatial::attenuation::AttenuationModel::Linear,
                    &self.memory(),
                )?,
                state: VoiceState::Playing,
                bus: play.bus,
                playback_position: 0,
            };
            let monitor = VoiceMonitor::new(&[], format.sample_rate(), 0.0, 0.0, &self.memory())?;
            let allocation = self
                .voice_pool
                .allocate_reversible(voice)
                .inspect_err(|_| {
                    self.diagnostics.reject_voice();
                })?;
            let voice_id = allocation.id;
            let time_stretch_format = (format.sample_rate(), format.channels());
            let ambisonic_options = ambisonic
                .as_ref()
                .map(|value| std::sync::Mutex::new(value.options()));
            let start = VoiceStart {
                ambisonic,
                resample_history,
                mix_matrix: None,
                default_mix_matrix: Some(default_mix_matrix),
                evicted_voice: allocation.evicted_voice(),
                time_stretch: None,
                ducking: acacia_audio_mixer::command::DuckingRamp::default(),
                key_off: false,
                preset_pending: false,
                virtualization: Default::default(),
                modulators: [None; acacia_audio_mixer::voice::modulation::MAX_MODULATORS],
                effects: Default::default(),
                sends: [None; acacia_audio_mixer::voice::routing::MAX_VOICE_SENDS],
                spatializer: None,
                listeners: Default::default(),
                monitor: Some(monitor.clone()),
                bus: play.bus,
                priority: play.priority,
                protected: play.concurrency.protected,
                start_at: None,
                start_frame: 0,
                looping: false,
                loop_region: None,
                fade_in: play.fade_in,
                volume: play.volume,
                playback_rate: 1.0,
                pan: 0.0,
                spatial: None,
            };
            let command = AudioCommand::PlayStream {
                voice_id,
                stream,
                release: None,
                start,
            };
            let ducking =
                match self.send_concurrent_start(voice_id, command, &play.concurrency, play.retiring) {
                    Ok(ducking) => ducking,
                    Err(error) => {
                        self.voice_pool.rollback(allocation);
                        return Err(error);
                    }
                };
            self.tracked_voices.commit_growth(storage);
            self.tracked_voices.insert_reserved(
                voice_id,
                TrackedVoice {
                    #[cfg(feature = "convolution")]
                    preset_load: Default::default(),
                    reverb_level: 1.0,
                    position: std::sync::Mutex::new(None),
                    geometry: None,
                    listener_occlusion: Default::default(),
                    ambisonic: ambisonic_options,
                    named_spatializer: None,
                    mix_channels: time_stretch_format.1,
                    mix_matrix: None,
                    listeners: std::sync::atomic::AtomicU16::new(
                        acacia_audio_spatial::spatial::listeners::ListenerSelection::default().bits(),
                    ),
                    ducking_sent: ducking.envelope.target,
                    ducking,
                    transition_source: None,
                    time_stretch: Default::default(),
                    time_stretch_format: Some(time_stretch_format),
                    time_stretch_prepared: false,
                    transpose_automation: Default::default(),
                    modulators: [None; acacia_audio_mixer::voice::modulation::MAX_MODULATORS],
                    oscillator: None,
                    graph: None,
                    granular: None,
                    midi: None,
                    tape_speed: 1.0,
                    automation: Default::default(),
                    pcm: std::array::from_fn(|_| None),
                    sends: [None; acacia_audio_mixer::voice::routing::MAX_VOICE_SENDS],
                    effect_order: Default::default(),
                    effects: std::array::from_fn(|_| None),
                    monitor: monitor.clone(),
                    clip: None,
                    looping: false,
                    loop_region: None,
                },
            );
            self.refresh_voice_concurrency();
            Ok((voice_id, monitor))
        }
    }
}

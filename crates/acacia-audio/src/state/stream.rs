use glam::Vec3;

use super::play::{validate_non_negative, validate_render_format};
use super::{AudioState, TrackedVoice};
use crate::command::{AudioCommand, VoiceStart};
use crate::voice::fade::Fade;
use crate::voice::scoring::VirtualVoice;
use crate::voice::source::VoiceState;
use crate::voice::stream::StreamingVoiceConsumer;
use crate::{AudioError, BusId, VoiceId, VoiceMonitor};

/// How a live stream starts.
pub(crate) struct StreamPlay {
    pub(crate) ambisonic: Option<crate::AmbisonicOptions>,
    pub(crate) retiring: Option<VoiceId>,
    pub(crate) concurrency: crate::ConcurrencyOptions,
    pub(crate) bus: BusId,
    pub(crate) volume: f32,
    pub(crate) priority: u8,
    pub(crate) fade_in: Fade,
}

impl AudioState {
    pub fn stream_buffers(&self) -> crate::StreamBufferOptions {
        crate::StreamBufferOptions {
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
        options: crate::StreamBufferOptions,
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

    pub fn stream_buffer_status(&self) -> crate::StreamBufferStatus {
        self.diagnostics.stream_buffers()
    }

    pub fn play_pcm_stream(
        &mut self,
        options: crate::AudioPcmStreamOptions,
    ) -> Result<crate::AudioPcmStream, AudioError> {
        options.validate()?;
        validate_render_format(
            options.sample_rate,
            options.channels,
            self.clock.sample_rate(),
        )?;
        crate::mixer::topology::GraphLayout::with_config(&self.runtime_config, |layout| {
            layout
                .index(options.bus)
                .map(|_| ())
                .ok_or_else(|| AudioError::InvalidBus(options.bus.0.to_string()))
        })?;
        let (producer, consumer) = crate::voice::stream::streaming_voice_with_drift(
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
        Ok(crate::AudioPcmStream {
            producer,
            voice,
            monitor,
            finished: false,
        })
    }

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
        let resample_history =
            crate::PreparedResampleHistory::new(stream.monitor().channels(), &self.memory())?;
        let default_mix_matrix = self.default_mix_matrix(
            &crate::SpeakerLayout::for_channels(stream.monitor().channels())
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
            attenuation_model: crate::PreparedAttenuation::copy(
                &crate::AttenuationModel::Linear,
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
            .map(|value| std::sync::Mutex::new(value.options));
        let start = VoiceStart {
            ambisonic,
            resample_history,
            mix_matrix: None,
            default_mix_matrix: Some(default_mix_matrix),
            evicted_voice: allocation.evicted_voice(),
            time_stretch: None,
            ducking: crate::command::DuckingRamp::default(),
            key_off: false,
            preset_pending: false,
            virtualization: Default::default(),
            modulators: [None; crate::MAX_MODULATORS],
            effects: Default::default(),
            sends: [None; crate::voice::routing::MAX_VOICE_SENDS],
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
                    crate::ListenerSelection::default().bits(),
                ),
                ducking_sent: ducking.envelope.target,
                ducking,
                transition_source: None,
                time_stretch: Default::default(),
                time_stretch_format: Some(time_stretch_format),
                time_stretch_prepared: false,
                transpose_automation: Default::default(),
                modulators: [None; crate::MAX_MODULATORS],
                oscillator: None,
                graph: None,
                granular: None,
                midi: None,
                tape_speed: 1.0,
                automation: Default::default(),
                pcm: std::array::from_fn(|_| None),
                sends: [None; crate::voice::routing::MAX_VOICE_SENDS],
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

//! The microphone as a voice on a bus.
//!
//! A monitor voice is a streaming voice fed straight from the device
//! callback at the stable capture rate and width; the mixer converts it for the
//! bus like any other stream, so it passes through the bus effects and
//! meters. The producer lives in the capture's shared state where the
//! callback reaches it without waiting: the game installs it when monitoring
//! starts and takes it back when the voice is done, finishing it so the mixer
//! plays out what is queued. A finished producer stays with the input until
//! the mixer has released the ring, and is freed on the game thread.

use crate::AudioOutputFormat;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioBusId, AudioConcurrencyOptions, AudioError, AudioMemory, AudioVoiceId};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_voice::drift::{AudioInputDriftOptions, AudioInputDriftStatus};
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::source::AudioPlaybackState;
use acacia_audio_voice::voice::stream::StreamingVoiceProducerInternal;
use acacia_audio_voice::voice::stream::{StreamingVoiceConsumer, StreamingVoiceProducer, streaming_voice_with_drift};

use super::{Capture, SessionState};

/// The voice ring holds four times the latency: one part fills before the
/// voice starts, the rest takes callback jitter.
const RING_LATENCY_FACTOR: u32 = 4;

/// How a live stream starts.
pub struct StreamPlay {
    pub ambisonic: Option<acacia_audio_spatial::AudioAmbisonicOptions>,
    pub retiring: Option<AudioVoiceId>,
    pub concurrency: AudioConcurrencyOptions,
    pub bus: AudioBusId,
    pub volume: f32,
    pub priority: acacia_audio_core::AudioPriority,
    pub fade_in: AudioFade,
}

/// The audio a monitor plays its voice on: `Audio` of `acacia-audio-device`.
pub trait MonitorHost {
    fn runtime_config(&self) -> &AudioMixerSettings;
    fn output_format(&self) -> Option<&AudioOutputFormat>;
    fn memory(&self) -> AudioMemory;
    /// Play a live stream as a tracked voice.
    fn play_stream(
        &mut self,
        stream: StreamingVoiceConsumer,
        play: StreamPlay,
    ) -> Result<(AudioVoiceId, AudioVoiceMonitor), AudioError>;
    fn voice_state(&self, voice: AudioVoiceId) -> AudioPlaybackState;
    fn stop(&mut self, voice: AudioVoiceId, fade: AudioFade) -> Result<(), AudioError>;
}

/// How to play the microphone back.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioInputMonitorOptions {
    pub concurrency: AudioConcurrencyOptions,
    /// The bus the voice plays on, with its effects and meters.
    pub bus: AudioBusId,
    pub volume: f32,
    pub priority: acacia_audio_core::AudioPriority,
    pub fade_in: AudioFade,
    /// Microphone audio queued before the voice starts, at the stable capture rate.
    /// The voice then plays that far behind the microphone; the queue takes
    /// callback jitter up to three times as long before frames drop.
    pub latency_ms: u32,
    /// Bounded clock correction. `None` uses a fixed conversion ratio.
    /// The queue may grow to fit the configured output block and filter.
    pub drift: Option<AudioInputDriftOptions>,
}

impl AudioInputMonitorOptions {
    /// Replaces [`Self::concurrency`].
    pub fn with_concurrency(mut self, concurrency: AudioConcurrencyOptions) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Replaces [`Self::bus`].
    pub fn with_bus(mut self, bus: AudioBusId) -> Self {
        self.bus = bus;
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Replaces [`Self::priority`].
    pub fn with_priority(mut self, priority: acacia_audio_core::AudioPriority) -> Self {
        self.priority = priority;
        self
    }

    /// Replaces [`Self::fade_in`].
    pub fn with_fade_in(mut self, fade_in: AudioFade) -> Self {
        self.fade_in = fade_in;
        self
    }

    /// Replaces [`Self::latency_ms`].
    pub fn with_latency_ms(mut self, latency_ms: u32) -> Self {
        self.latency_ms = latency_ms;
        self
    }

    /// Replaces [`Self::drift`].
    pub fn with_drift(mut self, drift: AudioInputDriftOptions) -> Self {
        self.drift = Some(drift);
        self
    }
}

impl Default for AudioInputMonitorOptions {
    fn default() -> Self {
        Self {
            concurrency: Default::default(),
            bus: AudioBusId::MASTER,
            volume: 1.0,
            priority: acacia_audio_core::AudioPriority::default(),
            fade_in: AudioFade::IMMEDIATE,
            latency_ms: 20,
            drift: Some(AudioInputDriftOptions::default()),
        }
    }
}
/// The monitor voice as the game sees it.
pub(super) struct Monitor {
    voice: AudioVoiceId,
    status: AudioVoiceMonitor,
}

impl SessionState {
    /// Play the microphone on a bus and return the voice, which `Audio`
    /// controls like any other: volume, pan, pause, stop. A running monitor
    /// is replaced. The voice ends on its own when the capture stops or the
    /// device is lost.
    pub fn monitor(
        &mut self,
        audio: &mut impl MonitorHost,
        options: &AudioInputMonitorOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        if options.latency_ms == 0 {
            return Err(AudioError::InvalidParameter {
                name: "latency_ms",
                reason: "must be longer than zero",
            });
        }
        if let Some(drift) = options.drift {
            drift.validate()?;
        }
        if self.capture.as_ref().is_some_and(Capture::lost) {
            return Err(AudioError::DeviceLost(self.close_lost()));
        }
        let Some(capture) = self.capture.as_mut() else {
            return Err(AudioError::InvalidParameter {
                name: "input",
                reason: "is not capturing",
            });
        };
        let mut latency_ms = options.latency_ms;
        if options.drift.is_some() {
            let config = audio.runtime_config();
            let output_rate = audio
                .output_format()
                .map_or(config.sample_rate, |format| format.sample_rate);
            let frames = (u64::from(config.buffer_size) * u64::from(capture.format.capture_sample_rate))
                .div_ceil(u64::from(output_rate.max(1)))
                + acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD as u64
                + 1;
            let minimum_ms = (frames * 1000).div_ceil(u64::from(capture.format.capture_sample_rate));
            latency_ms = latency_ms.max(minimum_ms.min(u64::from(u32::MAX)) as u32);
        }
        let (producer, consumer) = streaming_voice_with_drift(
            capture.format.capture_sample_rate,
            capture.format.capture_channels,
            latency_ms.saturating_mul(RING_LATENCY_FACTOR),
            options.drift,
            Some(&audio.memory()),
        )?;
        let (voice, status) = audio.play_stream(
            consumer,
            StreamPlay {
                ambisonic: None,
                retiring: capture.monitor.as_ref().map(|monitor| monitor.voice),
                concurrency: options.concurrency.clone(),
                bus: options.bus,
                volume: options.volume,
                priority: options.priority,
                fade_in: options.fade_in,
            },
        )?;
        let replaced = capture.shared.install_monitor(producer);
        capture.monitor = Some(Monitor { voice, status });
        if let Some(replaced) = replaced {
            self.retired.push(finished(replaced));
        }
        Ok(voice)
    }

    /// Stop the monitor voice behind `fade`. The capture keeps running.
    pub fn stop_monitor(&mut self, audio: &mut impl MonitorHost, fade: AudioFade) -> Result<(), AudioError> {
        let Some(voice) = self.monitor_voice() else {
            return Ok(());
        };
        if audio.voice_state(voice) != AudioPlaybackState::Invalid {
            audio.stop(voice, fade)?;
        }
        self.retire_monitor();
        Ok(())
    }

    /// The voice playing the microphone, while one is.
    pub fn monitor_voice(&self) -> Option<AudioVoiceId> {
        self.capture
            .as_ref()
            .and_then(|capture| capture.monitor.as_ref())
            .map(|monitor| monitor.voice)
    }

    pub fn monitor_drift(&self) -> Option<AudioInputDriftStatus> {
        self.capture.as_ref()?.shared.monitor_drift()
    }

    /// Take the producer back from the callback and let the voice play out
    /// what it holds.
    pub(super) fn retire_monitor(&mut self) {
        let Some(capture) = self.capture.as_mut() else {
            return;
        };
        capture.monitor = None;
        if let Some(producer) = capture.shared.take_monitor() {
            self.retired.push(finished(producer));
        }
    }
    /// Let go of a monitor whose voice the mixer ended, and of rings the
    /// mixer has released. The watch system calls this every frame.
    pub fn reap_monitor(&mut self) {
        let ended = self
            .capture
            .as_ref()
            .and_then(|capture| capture.monitor.as_ref())
            .is_some_and(|monitor| monitor.status.read().state.is_terminal());
        if ended {
            self.retire_monitor();
        }
        self.retired.retain(|producer| !producer.consumer_released());
    }
}

fn finished(mut producer: StreamingVoiceProducer) -> StreamingVoiceProducer {
    producer.finish();
    producer
}

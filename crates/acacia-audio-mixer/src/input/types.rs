use super::MAX_CHANNELS;
use acacia_audio_core::AudioError;

/// How to open the input device.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioInputOptions {
    /// The `AudioDeviceInfo::id` of an input device; `None` takes the host
    /// default.
    pub device: Option<String>,
    /// Channels that `read` delivers; 0 keeps the capture count (mono
    /// on Android and on the web, where the browser mixes the track to the
    /// count asked for).
    pub channels: u16,
    /// Zero-based device channel to capture as mono before reads, subscriptions,
    /// recording and monitoring. None retains all capture channels. Opening or
    /// recovering a device without this channel fails instead of selecting another.
    pub source_channel: Option<u16>,
    /// Sample rate that `read` delivers; `None` follows the output clock,
    /// which needs no resampling when the device runs at the same rate.
    pub sample_rate: Option<u32>,
    /// How much audio the ring holds, at the stable capture rate, before frames drop.
    pub latency_ms: u32,
    /// Frames per device callback or Android read (per browser block on web);
    /// 0 leaves the choice to the host.
    pub buffer_size: u32,
    pub processing: super::AudioInputProcessingOptions,
}

impl AudioInputOptions {
    /// Replaces [`Self::device`].
    pub fn with_device(mut self, device: impl Into<String>) -> Self {
        self.device = Some(device.into());
        self
    }

    /// Replaces [`Self::channels`].
    pub fn with_channels(mut self, channels: u16) -> Self {
        self.channels = channels;
        self
    }

    /// Replaces [`Self::source_channel`].
    pub fn with_source_channel(mut self, source_channel: u16) -> Self {
        self.source_channel = Some(source_channel);
        self
    }

    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = Some(sample_rate);
        self
    }

    /// Replaces [`Self::latency_ms`].
    pub fn with_latency_ms(mut self, latency_ms: u32) -> Self {
        self.latency_ms = latency_ms;
        self
    }

    /// Replaces [`Self::buffer_size`].
    pub fn with_buffer_size(mut self, buffer_size: u32) -> Self {
        self.buffer_size = buffer_size;
        self
    }

    /// Replaces [`Self::processing`].
    pub fn with_processing(mut self, processing: super::AudioInputProcessingOptions) -> Self {
        self.processing = processing;
        self
    }
}

impl Default for AudioInputOptions {
    fn default() -> Self {
        Self {
            device: None,
            channels: 1,
            source_channel: None,
            sample_rate: None,
            latency_ms: 500,
            buffer_size: 0,
            processing: Default::default(),
        }
    }
}

impl AudioInputOptions {}

/// The format of an open capture on both sides of the conversion.
#[derive(Default, Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioInputFormat {
    pub buffering: crate::AudioStreamBuffering,
    pub device_id: String,
    pub device_name: String,
    pub device_sample_rate: u32,
    pub device_channels: u16,
    /// Stable PCM rate for subscriptions, recordings, monitoring and capture positions.
    pub capture_sample_rate: u32,
    /// Stable capture-ring width, retained when the hardware format changes.
    pub capture_channels: u16,
    /// The rate `read` delivers.
    pub sample_rate: u32,
    /// The channels `read` delivers.
    pub channels: u16,
}

impl AudioInputFormat {
    /// Replaces [`Self::buffering`].
    pub fn with_buffering(mut self, buffering: crate::AudioStreamBuffering) -> Self {
        self.buffering = buffering;
        self
    }

    /// Replaces [`Self::device_id`].
    pub fn with_device_id(mut self, device_id: impl Into<String>) -> Self {
        self.device_id = device_id.into();
        self
    }

    /// Replaces [`Self::device_name`].
    pub fn with_device_name(mut self, device_name: impl Into<String>) -> Self {
        self.device_name = device_name.into();
        self
    }

    /// Replaces [`Self::device_sample_rate`].
    pub fn with_device_sample_rate(mut self, device_sample_rate: u32) -> Self {
        self.device_sample_rate = device_sample_rate;
        self
    }

    /// Replaces [`Self::device_channels`].
    pub fn with_device_channels(mut self, device_channels: u16) -> Self {
        self.device_channels = device_channels;
        self
    }

    /// Replaces [`Self::capture_sample_rate`].
    pub fn with_capture_sample_rate(mut self, capture_sample_rate: u32) -> Self {
        self.capture_sample_rate = capture_sample_rate;
        self
    }

    /// Replaces [`Self::capture_channels`].
    pub fn with_capture_channels(mut self, capture_channels: u16) -> Self {
        self.capture_channels = capture_channels;
        self
    }

    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }

    /// Replaces [`Self::channels`].
    pub fn with_channels(mut self, channels: u16) -> Self {
        self.channels = channels;
        self
    }
}

/// Where the capture stands, in frames at `AudioInputFormat::capture_sample_rate`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioInputPosition {
    /// Frames that entered the ring since the capture started.
    pub captured: u64,
    /// Frames the game has read out.
    pub consumed: u64,
    /// The output DSP clock when the newest block arrived.
    pub dsp_sample: u64,
}

impl AudioInputPosition {
    /// Replaces [`Self::captured`].
    pub fn with_captured(mut self, captured: u64) -> Self {
        self.captured = captured;
        self
    }

    /// Replaces [`Self::consumed`].
    pub fn with_consumed(mut self, consumed: u64) -> Self {
        self.consumed = consumed;
        self
    }

    /// Replaces [`Self::dsp_sample`].
    pub fn with_dsp_sample(mut self, dsp_sample: u64) -> Self {
        self.dsp_sample = dsp_sample;
        self
    }
}

/// What a capture and its monitor voice lost since the capture started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioInputDiagnostics {
    /// Frames dropped because the ring was full.
    pub overflow_frames: u64,
    /// Ring overflow blocks plus host overrun notifications. The host may
    /// report an overrun without a frame count; those do not add overflow_frames.
    pub overflows: u64,
    /// Frames the monitor voice had no room to queue.
    pub monitor_overflow_frames: u64,
    /// Frames the mixer needed for the monitor voice before the microphone
    /// delivered them.
    pub monitor_underrun_frames: u64,
}

impl AudioInputDiagnostics {
    /// Replaces [`Self::overflow_frames`].
    pub fn with_overflow_frames(mut self, overflow_frames: u64) -> Self {
        self.overflow_frames = overflow_frames;
        self
    }

    /// Replaces [`Self::overflows`].
    pub fn with_overflows(mut self, overflows: u64) -> Self {
        self.overflows = overflows;
        self
    }

    /// Replaces [`Self::monitor_overflow_frames`].
    pub fn with_monitor_overflow_frames(mut self, monitor_overflow_frames: u64) -> Self {
        self.monitor_overflow_frames = monitor_overflow_frames;
        self
    }

    /// Replaces [`Self::monitor_underrun_frames`].
    pub fn with_monitor_underrun_frames(mut self, monitor_underrun_frames: u64) -> Self {
        self.monitor_underrun_frames = monitor_underrun_frames;
        self
    }
}

pub trait AudioInputOptionsInternal: Sized {
    fn capacity_frames(&self, sample_rate: u32) -> Result<usize, AudioError>;

    fn capture_channels(&self, device_channels: u16) -> Result<u16, AudioError>;

    fn validate(&self) -> Result<(), AudioError>;
}

impl AudioInputOptionsInternal for AudioInputOptions {
    fn capacity_frames(&self, sample_rate: u32) -> Result<usize, AudioError> {
        let frames = (u64::from(self.latency_ms) * u64::from(sample_rate) / 1_000).max(1);
        usize::try_from(frames).map_err(|_| AudioError::InvalidParameter {
            name: "latency_ms",
            reason: "capture ring capacity exceeds the platform address space",
        })
    }

    fn capture_channels(&self, device_channels: u16) -> Result<u16, AudioError> {
        match self.source_channel {
            Some(channel) if channel >= device_channels => Err(AudioError::InvalidParameter {
                name: "source_channel",
                reason: "selected channel is unavailable on the input device",
            }),
            Some(_) => Ok(1),
            None => Ok(device_channels),
        }
    }

    fn validate(&self) -> Result<(), AudioError> {
        if self.device.as_deref() == Some("") {
            return Err(AudioError::InvalidParameter {
                name: "device",
                reason: "must name a device or be None",
            });
        }
        if self.channels > MAX_CHANNELS {
            return Err(AudioError::InvalidParameter {
                name: "channels",
                reason: "must be at most 64",
            });
        }
        if self.source_channel.is_some_and(|channel| channel >= MAX_CHANNELS) {
            return Err(AudioError::InvalidParameter {
                name: "source_channel",
                reason: "must be below 64",
            });
        }
        if self.sample_rate == Some(0) {
            return Err(AudioError::InvalidParameter {
                name: "sample_rate",
                reason: "must be above zero",
            });
        }
        if self.latency_ms == 0 {
            return Err(AudioError::InvalidParameter {
                name: "latency_ms",
                reason: "must be longer than zero",
            });
        }
        Ok(())
    }
}

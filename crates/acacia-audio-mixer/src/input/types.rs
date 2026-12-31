use super::MAX_CHANNELS;
use acacia_audio_core::AudioError;

/// How to open the input device.
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// Where the capture stands, in frames at `AudioInputFormat::capture_sample_rate`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioInputPosition {
    /// Frames that entered the ring since the capture started.
    pub captured: u64,
    /// Frames the game has read out.
    pub consumed: u64,
    /// The output DSP clock when the newest block arrived.
    pub dsp_sample: u64,
}

/// What a capture and its monitor voice lost since the capture started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

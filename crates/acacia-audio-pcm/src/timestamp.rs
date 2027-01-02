#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioTimestampSource {
    #[default]
    Estimated,
    Host,
    AudioContext,
    Dsp,
}

/// Metadata for the first delivered PCM frame. Source and DSP positions
/// round down after rate conversion. Microphone DSP positions are estimates
/// because host and output callbacks are independent; mixer taps are exact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioPcmRead {
    pub frames: usize,
    pub source_frame: u64,
    /// Monotonic time within the capture host's clock. Origins need not be
    /// shared by different input sessions or the output stream.
    pub host_time_nanos: u64,
    pub dsp_sample: u64,
    pub dsp_sample_rate: u32,
    /// Source frames omitted before this read, reported once at each gap.
    pub dropped_frames: u64,
    pub discontinuous: bool,
    pub timestamp_source: AudioTimestampSource,
}

impl AudioPcmRead {
    /// Replaces [`Self::frames`].
    pub fn with_frames(mut self, frames: usize) -> Self {
        self.frames = frames;
        self
    }

    /// Replaces [`Self::source_frame`].
    pub fn with_source_frame(mut self, source_frame: u64) -> Self {
        self.source_frame = source_frame;
        self
    }

    /// Replaces [`Self::host_time_nanos`].
    pub fn with_host_time_nanos(mut self, host_time_nanos: u64) -> Self {
        self.host_time_nanos = host_time_nanos;
        self
    }

    /// Replaces [`Self::dsp_sample`].
    pub fn with_dsp_sample(mut self, dsp_sample: u64) -> Self {
        self.dsp_sample = dsp_sample;
        self
    }

    /// Replaces [`Self::dsp_sample_rate`].
    pub fn with_dsp_sample_rate(mut self, dsp_sample_rate: u32) -> Self {
        self.dsp_sample_rate = dsp_sample_rate;
        self
    }

    /// Replaces [`Self::dropped_frames`].
    pub fn with_dropped_frames(mut self, dropped_frames: u64) -> Self {
        self.dropped_frames = dropped_frames;
        self
    }

    /// Replaces [`Self::discontinuous`].
    pub fn with_discontinuous(mut self, discontinuous: bool) -> Self {
        self.discontinuous = discontinuous;
        self
    }

    /// Replaces [`Self::timestamp_source`].
    pub fn with_timestamp_source(mut self, timestamp_source: AudioTimestampSource) -> Self {
        self.timestamp_source = timestamp_source;
        self
    }
}

impl AudioPcmRead {}

#[derive(Debug, Clone, Copy)]
pub struct CaptureTimestamp {
    pub host_time_nanos: u64,
    /// Delay between capture of the first frame and this callback.
    pub callback_delay_nanos: u64,
    pub source: AudioTimestampSource,
}

impl CaptureTimestamp {
    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub fn advance(self, frames: usize, sample_rate: u32) -> Self {
        let nanos = (frames as u128 * 1_000_000_000 / u128::from(sample_rate)).min(u128::from(u64::MAX)) as u64;
        Self {
            host_time_nanos: self.host_time_nanos.saturating_add(nanos),
            callback_delay_nanos: self.callback_delay_nanos.saturating_sub(nanos),
            source: self.source,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CaptureBlock {
    pub timestamp: AudioPcmRead,
    pub frames: usize,
}

pub trait AudioPcmReadInternal: Sized {
    fn advance(&self, frames: f64, device_rate: u32) -> Self;
}

impl AudioPcmReadInternal for AudioPcmRead {
    fn advance(&self, frames: f64, device_rate: u32) -> Self {
        let frames = frames.max(0.0);
        Self {
            frames: 0,
            source_frame: self.source_frame.saturating_add(frames as u64),
            host_time_nanos: self
                .host_time_nanos
                .saturating_add((frames * 1_000_000_000.0 / f64::from(device_rate)) as u64),
            dsp_sample: self
                .dsp_sample
                .saturating_add((frames * f64::from(self.dsp_sample_rate) / f64::from(device_rate)) as u64),
            dropped_frames: 0,
            discontinuous: false,
            ..*self
        }
    }
}

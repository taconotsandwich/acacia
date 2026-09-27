#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioInputTimestampSource {
    #[default]
    Estimated,
    Host,
    AudioContext,
}

/// Metadata for the first delivered frame. Device and DSP positions round
/// down to whole frames after rate conversion. `dsp_sample` estimates the
/// position on the output clock; host and output callbacks are independent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioInputRead {
    pub frames: usize,
    pub device_frame: u64,
    /// Monotonic time within the capture host's clock. Origins need not be
    /// shared by different input sessions or the output stream.
    pub host_time_nanos: u64,
    pub dsp_sample: u64,
    pub dsp_sample_rate: u32,
    /// Device frames omitted before this read, reported once at each gap.
    pub dropped_frames: u64,
    pub discontinuous: bool,
    pub timestamp_source: AudioInputTimestampSource,
}

impl AudioInputRead {
    pub(super) fn advance(&self, frames: f64, device_rate: u32) -> Self {
        let frames = frames.max(0.0);
        Self {
            frames: 0,
            device_frame: self.device_frame.saturating_add(frames as u64),
            host_time_nanos: self
                .host_time_nanos
                .saturating_add((frames * 1_000_000_000.0 / f64::from(device_rate)) as u64),
            dsp_sample: self.dsp_sample.saturating_add(
                (frames * f64::from(self.dsp_sample_rate) / f64::from(device_rate)) as u64,
            ),
            dropped_frames: 0,
            discontinuous: false,
            ..*self
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CaptureTimestamp {
    pub host_time_nanos: u64,
    /// Delay between capture of the first frame and this callback.
    pub callback_delay_nanos: u64,
    pub source: AudioInputTimestampSource,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CaptureBlock {
    pub timestamp: AudioInputRead,
    pub frames: usize,
}

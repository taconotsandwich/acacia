#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderLimits {
    pub max_frames: usize,
    pub out_channels: usize,
    pub max_source_channels: u16,
    pub max_rate_ratio: f32,
    pub max_playback_rate: f32,
}

impl RenderLimits {
    pub fn new(max_frames: usize, out_channels: usize) -> Self {
        Self {
            max_frames: max_frames.max(1),
            out_channels: out_channels.clamp(1, acacia_audio_core::MAX_AUDIO_CHANNELS),
            max_source_channels: acacia_audio_core::MAX_AUDIO_CHANNELS as u16,
            max_rate_ratio: 4.0,
            max_playback_rate: 4.0,
        }
    }

    pub(crate) fn normalized(self) -> Self {
        Self {
            max_frames: self.max_frames.max(1),
            out_channels: self
                .out_channels
                .clamp(1, acacia_audio_core::MAX_AUDIO_CHANNELS),
            max_source_channels: self
                .max_source_channels
                .clamp(1, acacia_audio_core::MAX_AUDIO_CHANNELS as u16),
            max_rate_ratio: finite_positive_or(self.max_rate_ratio, 4.0).min(4.0),
            max_playback_rate: finite_positive_or(self.max_playback_rate, 4.0)
                .clamp(1.0 / 16.0, 4.0),
        }
    }

    pub(crate) fn sample_capacity(self) -> usize {
        self.max_frames.saturating_mul(self.out_channels)
    }

    pub(crate) fn decoded_capacity(self) -> usize {
        let frames = (self.max_frames as f64
            * f64::from(self.max_rate_ratio)
            * f64::from(self.max_playback_rate))
        .ceil() as usize;
        frames
            .saturating_add(acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD + 1)
            .saturating_mul(usize::from(self.max_source_channels))
    }
}

fn finite_positive_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

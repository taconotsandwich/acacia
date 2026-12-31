//! What the voices' callers need of the voice options. Games cannot name this
//! module.

use crate::voice::time_stretch::{AudioTimeStretchQuality, processor};

/// Upper bound in native source frames across the supported tempo,
/// transposition and playback-rate ranges.
pub const fn max_lookahead_frames(quality: AudioTimeStretchQuality) -> u32 {
    (window_frames(quality)
        + window_frames(quality) / 32
        + (acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD + 1) * 16
        + processor::PCM_CAPACITY * 4
        + 4) as u32
}

pub const fn window_frames(quality: AudioTimeStretchQuality) -> usize {
    match quality {
        AudioTimeStretchQuality::LowLatency => 512,
        AudioTimeStretchQuality::Balanced => 2048,
        AudioTimeStretchQuality::HighQuality => 4096,
    }
}

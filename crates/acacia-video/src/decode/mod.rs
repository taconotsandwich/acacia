//! FFmpeg-backed video decoding.
//!
//! Containers stay compressed in [`crate::VideoClip`]. Each presented surface
//! owns one [`ffmpeg::FfmpegDecoder`] that pulls frames on demand and converts
//! them to tightly packed RGBA8 for the UI renderer.

pub mod ffmpeg;

use std::sync::Arc;

use thiserror::Error;

/// A single decoded frame: tightly-packed RGBA8 pixels plus presentation
/// timing. `rgba.len() == width * height * 4`.
#[derive(Clone)]
pub struct VideoFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Presentation timestamp, seconds from the start of the clip.
    pub pts: f64,
    /// How long this frame is shown, in seconds.
    pub duration: f64,
}

impl std::fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pts", &self.pts)
            .field("duration", &self.duration)
            .field("rgba_len", &self.rgba.len())
            .finish()
    }
}

/// A decoded audio track that accompanies a video, as interleaved f32 PCM.
/// `samples.len() == frame_count * channels`.
#[derive(Clone)]
pub struct VideoAudioTrack {
    pub samples: Arc<[f32]>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl std::fmt::Debug for VideoAudioTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoAudioTrack")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .field("samples", &self.samples.len())
            .finish()
    }
}

/// Audio stream metadata available without decoding the full PCM payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoAudioMetadata {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Error)]
pub enum VideoError {
    #[error("video decode failed: {0}")]
    Decode(String),
    #[error("unsupported video format: {0}")]
    Unsupported(String),
    #[error("video has no frames")]
    Empty,
}

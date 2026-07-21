//! Codec-agnostic decode seam.
//!
//! Every concrete codec lives behind the [`VideoDecoder`] trait. The
//! foundational slice ships pure-Rust implementations ([`gif::GifDecoder`] and
//! [`avi::AviDecoder`]); compressed delivery codecs can be added later as
//! additional `VideoDecoder` impls without touching the playback or render code.

pub mod avi;
#[cfg(feature = "codec-ffmpeg")]
pub mod ffmpeg;
pub mod gif;
pub mod riff;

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

/// Container/codec a clip was decoded from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    /// Animated GIF (pure-Rust, intra-only, no audio).
    Gif,
    /// Motion-JPEG in an AVI container (pure-Rust, optional PCM audio).
    Mjpeg,
    /// AV1 (decoded via ffmpeg; feature `codec-ffmpeg`).
    Av1,
    /// H.264 / AVC (decoded via ffmpeg; feature `codec-ffmpeg`).
    H264,
}

impl VideoCodec {
    pub fn as_str(self) -> &'static str {
        match self {
            VideoCodec::Gif => "gif",
            VideoCodec::Mjpeg => "mjpeg",
            VideoCodec::Av1 => "av1",
            VideoCodec::H264 => "h264",
        }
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

#[derive(Debug, Error)]
pub enum VideoError {
    #[error("video decode failed: {0}")]
    Decode(String),
    #[error("unsupported video format: {0}")]
    Unsupported(String),
    #[error("video has no frames")]
    Empty,
}

/// A streaming video source: pull frames in presentation order and reposition
/// by time.
///
/// The eager decoders ([`gif::GifDecoder`], [`avi::AviDecoder`]) decode every
/// frame up front and implement the stream trivially over an in-memory vector
/// plus a cursor; the ffmpeg backend decodes on demand. Callers drive playback
/// with [`VideoDecoder::next_frame`] / [`VideoDecoder::seek`]; the asset loader
/// bakes an eager clip with the provided [`VideoDecoder::collect_frames`] drain.
pub trait VideoDecoder: Send {
    /// Pixel dimensions of the video.
    fn dimensions(&self) -> (u32, u32);
    /// Nominal frame rate (frames per second).
    fn frame_rate(&self) -> f32;
    /// Total duration of the clip, in seconds.
    fn duration(&self) -> f64;
    /// Number of frames in the clip.
    fn frame_count(&self) -> usize;
    /// The decoder's audio track, if it carries one. Default: no audio (GIF).
    fn audio(&self) -> Option<VideoAudioTrack> {
        None
    }

    /// Decode and return the next frame in presentation order; `None` at end of
    /// stream.
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError>;

    /// Reposition so the next [`VideoDecoder::next_frame`] resumes at or before
    /// `time` seconds (the nearest preceding keyframe; the caller decodes
    /// forward to the exact frame). `time` is clamped to `[0, duration]`.
    fn seek(&mut self, time: f64) -> Result<(), VideoError>;

    /// Drain every remaining frame from the current position into a vector. The
    /// asset loader bakes an eager [`crate::clip::VideoClip`] with this; the
    /// default rewinds to the start and pulls to end of stream.
    fn collect_frames(&mut self) -> Result<Vec<VideoFrame>, VideoError> {
        self.seek(0.0)?;
        let mut frames = Vec::new();
        while let Some(frame) = self.next_frame()? {
            frames.push(frame);
        }
        Ok(frames)
    }
}

/// Index of the frame that should be presented at `time` seconds.
///
/// `time` is clamped to `>= 0`. Callers wrap `time` themselves (modulo total
/// duration) to implement looping. Returns 0 when `frames` is empty.
pub fn frame_index_at(frames: &[VideoFrame], time: f64) -> usize {
    if frames.is_empty() {
        return 0;
    }
    let t = time.max(0.0);
    for (i, frame) in frames.iter().enumerate() {
        if t < frame.pts + frame.duration {
            return i;
        }
    }
    frames.len() - 1
}

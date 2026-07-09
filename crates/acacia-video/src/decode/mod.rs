//! Codec-agnostic decode seam.
//!
//! Every concrete codec lives behind the [`VideoDecoder`] trait. The
//! foundational slice ships one pure-Rust implementation ([`gif::GifDecoder`]);
//! compressed delivery codecs (H.264, VP9) can be added later as additional
//! `VideoDecoder` impls without touching the playback or render code.

#[cfg(feature = "codec-av1")]
pub mod av1;
pub mod avi;
pub mod gif;
#[cfg(feature = "codec-h264")]
pub mod h264;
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
    /// AV1 (decoded via system dav1d; feature `codec-av1`).
    Av1,
    /// H.264 / AVC (decoded via openh264; feature `codec-h264`).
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

/// Convert an 8-bit I420 (YUV 4:2:0) frame to tightly-packed RGBA8, using the
/// BT.601 limited-range coefficients. Chroma planes are half-resolution and
/// nearest-sampled. `y`/`u`/`v` may carry row padding via their strides.
///
/// Shared by the compressed-codec decoders, whose libraries hand back planar
/// YUV (the GIF/MJPEG paths already produce RGBA directly).
#[cfg(any(feature = "codec-av1", feature = "codec-h264"))]
pub fn i420_to_rgba(
    y: &[u8],
    u: &[u8],
    v: &[u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let mut rgba = vec![0u8; width * height * 4];
    for row in 0..height {
        let y_row = row * y_stride;
        let c_row = (row / 2) * uv_stride;
        for col in 0..width {
            let yv = f32::from(y[y_row + col]);
            let uu = f32::from(u[c_row + col / 2]) - 128.0;
            let vv = f32::from(v[c_row + col / 2]) - 128.0;
            // BT.601 limited range (Y in 16..235).
            let yc = 1.164 * (yv - 16.0);
            let r = yc + 1.596 * vv;
            let g = yc - 0.392 * uu - 0.813 * vv;
            let b = yc + 2.017 * uu;
            let o = (row * width + col) * 4;
            rgba[o] = r.clamp(0.0, 255.0) as u8;
            rgba[o + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[o + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[o + 3] = 255;
        }
    }
    rgba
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

/// A decoded video source that can be sampled by presentation time.
///
/// The slice's [`gif::GifDecoder`] decodes every frame up front, so the
/// accessors are simple index lookups. A future streaming decoder would
/// implement the same surface over a sliding window of decoded frames.
pub trait VideoDecoder: Send {
    /// Pixel dimensions of the video.
    fn dimensions(&self) -> (u32, u32);
    /// Nominal frame rate (frames per second).
    fn frame_rate(&self) -> f32;
    /// Total duration of the clip, in seconds.
    fn duration(&self) -> f64;
    /// Number of decoded frames available.
    fn frame_count(&self) -> usize;
    /// Borrow a decoded frame by index.
    fn frame(&self, index: usize) -> Option<&VideoFrame>;

    /// Collect every decoded frame into an owned vector. Used by the asset
    /// loader to bake a [`crate::clip::VideoClip`] (the slice decodes the whole
    /// clip up front; a streaming decoder would not implement playback this
    /// way).
    fn collect_frames(&self) -> Vec<VideoFrame> {
        (0..self.frame_count())
            .filter_map(|i| self.frame(i).cloned())
            .collect()
    }

    /// The decoder's audio track, if it carries one. Default: no audio (GIF).
    fn audio(&self) -> Option<VideoAudioTrack> {
        None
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

//! FFmpeg-backed video decoding.
//!
//! Containers stay compressed in [`crate::VideoClip`]. Each presented surface
//! owns one [`ffmpeg::FfmpegDecoder`] that pulls frames on demand and hands
//! them back as planar YUV.

pub mod ffmpeg;

mod backend;
mod convert;

use std::sync::Arc;

use thiserror::Error;

use crate::format::VideoAudioCodec;

pub use backend::{DecodeInterrupt, VideoDecoder};
pub use convert::PlaneError;

/// Three separately allocated `R8Unorm` planes with 2x2 chroma subsampling.
///
/// This is the layout `wgpu::ExternalTextureFormat::Yu12` names, and the layout
/// every AV1 decoder produces. Rows carry their own stride because decoders
/// align them; `stride >= width` for luma and `>= width.div_ceil(2)` for chroma.
#[derive(Clone)]
pub struct Yuv420Planes {
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub y_stride: usize,
    pub uv_stride: usize,
}

impl std::fmt::Debug for Yuv420Planes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Yuv420Planes")
            .field("y_len", &self.y.len())
            .field("u_len", &self.u.len())
            .field("v_len", &self.v.len())
            .field("y_stride", &self.y_stride)
            .field("uv_stride", &self.uv_stride)
            .finish()
    }
}

/// Decoded pixel data.
///
/// Deliberately **no CPU RGBA8 variant**: nothing in the playback pipeline
/// produces one, and publishing it would oblige every decoder added later to
/// convert on the CPU forever. Presentation converts from planar YUV instead.
///
/// `#[non_exhaustive]` so semiplanar NV12 and a decoder-owned GPU image can
/// join the enum without breaking the contract.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum FramePayload {
    Yuv420Planar(Yuv420Planes),
}

/// How luma and chroma map back to R, G, and B.
///
/// AV1 signals this in its sequence header and FFmpeg reports it per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorMatrix {
    /// HD and everything the canonical profile targets.
    #[default]
    Bt709,
    /// SD material, and what FFmpeg falls back to for small frames.
    Bt601,
}

/// Whether the samples span the full 0-255 range or the studio-limited subset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorRange {
    /// Luma 16-235, chroma 16-240. The default for broadcast-derived material.
    #[default]
    Limited,
    /// Luma and chroma both 0-255.
    Full,
}

/// A single decoded frame: planar pixel data, the colour metadata needed to
/// interpret it, and presentation timing.
///
/// `#[non_exhaustive]`: the display metadata Lane 7 pins down -- rotation,
/// pixel aspect ratio, clean aperture -- lands here without a breaking change.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct VideoFrame {
    pub payload: FramePayload,
    pub width: u32,
    pub height: u32,
    pub matrix: ColorMatrix,
    pub range: ColorRange,
    /// Presentation timestamp, seconds from the start of the clip.
    pub pts: f64,
    /// How long this frame is shown, in seconds.
    pub duration: f64,
}

impl VideoFrame {
    /// Convert to tightly packed RGBA8, `width * height * 4` bytes.
    ///
    /// The editor's poster and thumbnail paths want pixels on the CPU and
    /// always will. The playback path uses this only until the planar upload
    /// and its shader land, after which it uploads the planes untouched.
    pub fn to_rgba8(&self) -> Result<Vec<u8>, PlaneError> {
        let FramePayload::Yuv420Planar(planes) = &self.payload;
        convert::yuv420_to_rgba8(planes, self.width, self.height, self.matrix, self.range)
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
    pub codec: VideoAudioCodec,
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

impl From<PlaneError> for VideoError {
    fn from(error: PlaneError) -> Self {
        Self::Decode(error.to_string())
    }
}

#[cfg(test)]
#[path = "../tests/backend/mod.rs"]
mod tests;

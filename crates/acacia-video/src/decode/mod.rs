//! Video decoding, and the choice of what does it.
//!
//! Containers stay compressed in [`crate::VideoClip`]. Each presented surface
//! owns one [`VideoDecoder`] that pulls frames on demand and hands them back as
//! planar YUV; [`registry`] decides which backend produced it, per device
//! rather than per build. [`av1`] decodes the canonical profile, which is the
//! only profile the engine plays -- nothing here links FFmpeg, and reading
//! arbitrary author media is `acacia-video-ffmpeg`'s job in the editor.

pub mod registry;

pub mod av1;

mod backend;
mod convert;

use std::sync::{Arc, OnceLock};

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
    /// A frame carrying only what a decoder cannot avoid knowing: the pixels
    /// and their extent. Colour and timing are assigned afterwards, through
    /// the public fields.
    ///
    /// Public because a decode backend can live in another crate -- the
    /// editor's FFmpeg one does -- and `#[non_exhaustive]` is exactly what
    /// stops such a crate writing this struct out field by field. Leaving the
    /// rest to assignment is what keeps that promise: a field added here later
    /// takes a default and every backend outside this crate still compiles,
    /// which is the reason the attribute is on the type at all.
    ///
    /// The defaults are the two fallbacks every decoder already reaches for
    /// when a container signals nothing: BT.709, limited range.
    pub fn new(payload: FramePayload, width: u32, height: u32) -> Self {
        Self {
            payload,
            width,
            height,
            matrix: ColorMatrix::Bt709,
            range: ColorRange::Limited,
            pts: 0.0,
            duration: 0.0,
        }
    }

    /// Convert to tightly packed RGBA8, `width * height * 4` bytes.
    ///
    /// For the paths that want pixels on the CPU and always will: the editor's
    /// poster frames and thumbnails. **Playback does not call this** -- it
    /// uploads the planes untouched and converts per fragment with
    /// [`Self::yuv_conversion_matrix`], which is why a full-frame colour
    /// conversion no longer runs once per frame per surface.
    pub fn to_rgba8(&self) -> Result<Vec<u8>, PlaneError> {
        let FramePayload::Yuv420Planar(planes) = &self.payload;
        convert::yuv420_to_rgba8(planes, self.width, self.height, self.matrix, self.range)
    }

    /// This frame's YUV-to-R'G'B' matrix, column-major, for a shader uniform.
    ///
    /// Takes normalized `(Y, Cb, Cr, 1)` -- what sampling three `R8Unorm`
    /// planes yields -- to non-linear R'G'B'. The result is *encoded* colour:
    /// applying the transfer function is the presenter's job, and stating so
    /// out loud is the point, since the old path silently assumed sRGB.
    ///
    /// Handing out a matrix rather than a `ColorMatrix` and a `ColorRange` is
    /// what lets the presentation crate stay ignorant of video: it uploads
    /// sixteen floats, and every codec question stays on this side.
    pub fn yuv_conversion_matrix(&self) -> [f32; 16] {
        convert::yuv_conversion_matrix(self.matrix, self.range)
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
#[non_exhaustive]
pub enum VideoError {
    #[error("video decode failed: {0}")]
    Decode(String),
    #[error("unsupported video format: {0}")]
    Unsupported(String),
    #[error("video has no frames")]
    Empty,
    /// The clip never opened. Raised by the playback path rather than by a
    /// decoder, which is why no decode site constructs it: by the time a
    /// backend is asked for anything, the source is already open.
    #[error("video source unavailable: {0}")]
    Source(String),
}

impl VideoError {
    /// How a game should classify this failure. See
    /// [`crate::error::VideoErrorCategory`] for why the decoder's own
    /// vocabulary is not what crosses the ABI.
    pub fn category(&self) -> crate::error::VideoErrorCategory {
        use crate::error::VideoErrorCategory as Category;

        match self {
            Self::Decode(_) => Category::Decode,
            Self::Unsupported(_) => Category::Unsupported,
            Self::Empty => Category::Empty,
            Self::Source(_) => Category::Source,
        }
    }
}

impl From<PlaneError> for VideoError {
    fn from(error: PlaneError) -> Self {
        Self::Decode(error.to_string())
    }
}

/// Open the terminal backend directly, without asking the registry.
///
/// Loading a clip is what *discovers* its codec and container, so it has
/// nothing to build a [`registry::DecodeRequest`] from yet. Going to the
/// terminal backend is the right answer rather than a shortcut: it is the one
/// backend guaranteed to be present, and every other backend decodes the same
/// bitstream, so what it reports about a clip does not vary by device.
pub(crate) fn open_canonical(
    source: Arc<dyn crate::source::VideoSource>,
    decode_audio: bool,
) -> Result<Box<dyn VideoDecoder>, VideoError> {
    registry::DecodeBackend::open(
        &av1::Av1Backend,
        source,
        registry::DecodeOptions {
            decode_audio,
            ..registry::DecodeOptions::default()
        },
    )
}

/// The registry this build uses, assembled once per process.
///
/// Which backends exist is fixed at compile time; which of them may be chosen
/// is read from the environment, so a conformance run or a bug report can pin
/// the decoder without a rebuild. A bad override is an error rather than a
/// warning: silently decoding on a different backend than the one named would
/// make a conformance result meaningless.
pub fn default_registry() -> Result<&'static registry::BackendRegistry, VideoError> {
    static REGISTRY: OnceLock<Result<registry::BackendRegistry, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(build_default_registry)
        .as_ref()
        .map_err(|error| VideoError::Unsupported(error.clone()))
}

fn build_default_registry() -> Result<registry::BackendRegistry, String> {
    let backends: Vec<Arc<dyn registry::DecodeBackend>> =
        vec![Arc::new(av1::Av1Backend) as Arc<dyn registry::DecodeBackend>];
    // The software AV1 decoder is on by default. The policy's off-by-default
    // rule exists for hardware backends whose conformance suite has not run on
    // that class of device; this one has no device to be unproven on.
    let mut policy = registry::BackendPolicy::default().enable(registry::BackendId::Av1Software);
    if let Some(forced) = registry::forced_backend_from_env().map_err(|error| error.to_string())? {
        policy = policy.force(forced);
    }
    registry::BackendRegistry::new(backends)
        .map(|registry| registry.with_policy(policy))
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../tests/backend/mod.rs"]
mod tests;

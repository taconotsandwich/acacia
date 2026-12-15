//! Video decoding, and the choice of what does it.
//!
//! Containers stay compressed in [`crate::VideoClip`]. Each presented surface
//! owns one [`VideoDecoder`] that pulls frames on demand and hands them back as
//! planar YUV; [`registry`] decides which backend produced it, per device
//! rather than per build. [`av1`] decodes the canonical profile, which is the
//! only profile the engine plays -- nothing here links FFmpeg, and reading
//! arbitrary author media is `acacia-video-ffmpeg`'s job in the editor.

pub mod budget;
pub mod container;
pub mod limits;
pub mod registry;

pub mod av1;

#[cfg(feature = "audio")]
pub(crate) mod opus;

mod av1_common;
mod backend;
mod convert;
mod geometry;
mod seek;
mod timing;

use std::sync::{Arc, OnceLock};

use thiserror::Error;

use crate::format::VideoAudioCodec;

pub use av1_common::{
    Av1Feeding, OpenedAv1Track, cicp_frame_color, cicp_matrix_or_bt709, cicp_primaries, cicp_transfer,
};
pub use backend::{DecodeInterrupt, InterruptFlag, VideoDecoder};
pub use container::{AudioTrack, Demuxer, Packet, VideoTrack};
pub use convert::PlaneError;
pub use geometry::{CropRect, DisplayGeometry, IDENTITY_TRANSFORM, Rotation, compose};
pub use seek::SeekLanding;
pub use timing::{FrameTimeline, Placed};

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

impl Yuv420Planes {
    /// Copy three decoder-owned planes into owned rows.
    ///
    /// Every decoder lends its plane memory rather than handing it over -- it
    /// reuses those buffers for the next picture -- so a frame that outlives
    /// the call that produced it has to copy. This is where that copy belongs,
    /// and `try_reserve_exact` is the whole reason: a frame that will not fit
    /// reports [`PlaneError::Allocation`], where `to_vec` has no failure path
    /// and aborts the process instead. Playback allocates three of these per
    /// frame per surface and nothing else per frame at all, so this is the one
    /// allocation site on the decode path worth spelling out.
    ///
    /// Public because a decode backend can live in another crate -- the
    /// editor's FFmpeg one does -- and copying planes is the one thing every
    /// backend must do. The fields stay public, so this is the correct path
    /// rather than the only one; narrowing the struct to it is a decision
    /// about the frozen surface rather than about allocation.
    pub fn copy_from(y: &[u8], u: &[u8], v: &[u8], y_stride: usize, uv_stride: usize) -> Result<Self, PlaneError> {
        Ok(Self {
            y: copy_plane(y)?,
            u: copy_plane(u)?,
            v: copy_plane(v)?,
            y_stride,
            uv_stride,
        })
    }
}

/// Reserve exactly, then fill. Reserving first is what makes the failure
/// reportable: a `Vec` grown by `extend_from_slice` alone aborts when the
/// allocator says no.
fn copy_plane(source: &[u8]) -> Result<Vec<u8>, PlaneError> {
    let mut plane = Vec::new();
    plane
        .try_reserve_exact(source.len())
        .map_err(|_| PlaneError::Allocation)?;
    plane.extend_from_slice(source);
    Ok(plane)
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
/// A decoded 8-bit 4:2:0 frame resident on the GPU in an NV12 texture
/// exchange slot.
pub(crate) fn validate_nv12_dimensions(width: u32, height: u32) -> Result<(), PlaneError> {
    if width == 0 || height == 0 {
        return Err(PlaneError::Dimensions { width, height });
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct GpuNv12Frame {
    pub frame: acacia_gpu::ExchangeFrame,
    pub consumer: acacia_gpu::TextureConsumer,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum FramePayload {
    Yuv420Planar(Yuv420Planes),
    GpuNv12(GpuNv12Frame),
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

/// The chromaticities the R, G, and B samples are defined against.
///
/// Separate from [`ColorMatrix`], which AV1 signals separately and which
/// answers a different question: the matrix says how the *encoder* split
/// colour into luma and chroma, and the primaries say which three lights the
/// result was mixed from. Getting the matrix wrong shifts hues; getting the
/// primaries wrong rotates the whole gamut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorPrimaries {
    /// BT.709's, which are sRGB's exactly. The canonical profile, the output
    /// space, and what an unspecified signal is taken to mean.
    #[default]
    Bt709,
    /// The standard-definition family: BT.470M, BT.470BG (the 625-line PAL
    /// set), SMPTE 170M (the 525-line NTSC set), and EBU Tech 3213-E, which
    /// are four different sets of chromaticities.
    ///
    /// One variant rather than four because the decoder that must be correct
    /// everywhere cannot tell two of them apart -- see
    /// [`FrameColor::gamut_conversion_matrix`], which is also where the
    /// consequence is measured.
    Bt601,
    /// BT.2020's wide gamut. Wide gamut is not by itself high dynamic range:
    /// BT.2020 with an SDR transfer function is ordinary content and plays.
    Bt2020,
}

/// The curve that maps an encoded R'G'B' sample to display light.
///
/// A *display* curve, which is the half worth stating out loud. A camera's
/// BT.709 OETF is not this: presenting with its inverse and re-encoding for an
/// sRGB surface lifts an encoded 0.05 to 0.107 -- level 13 to level 27 -- which
/// is the washed-out-blacks error, and BT.1886's gamma 2.4 crushes the same
/// sample to zero in the other direction. Both were measured before this list
/// was written; see [`FrameColor::src_transfer_function`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransferFunction {
    /// sRGB's curve, and the one every ordinary video signal is presented
    /// with: BT.709, SMPTE 170M, BT.2020 10- and 12-bit, IEC 61966-2-1, and an
    /// unspecified signal all decode with it.
    #[default]
    Srgb,
    /// BT.470M's pure gamma 2.2. Close to sRGB -- 2.0 levels of mean error
    /// against it, 8.5 at worst -- but not the same curve.
    Gamma22,
    /// BT.470BG's pure gamma 2.8, which is far enough from sRGB to matter:
    /// 16.6 levels of mean error, 24.5 at worst.
    Gamma28,
    /// Samples that are already display light. Presenting one as sRGB is
    /// wrong by 48.2 levels on average.
    Linear,
}

/// How a frame's samples become colour, in the four terms
/// `wgpu::ExternalTextureDescriptor` states them in.
///
/// One value rather than four fields on [`VideoFrame`] because these are
/// answerable only together: the matrix undoes the luma/chroma split, the
/// transfer function undoes the encoding curve, and the gamut matrix moves the
/// result into the output space. A presenter that took three of them and
/// defaulted the fourth would produce a picture that is wrong in a way none of
/// the three can explain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameColor {
    pub matrix: ColorMatrix,
    pub range: ColorRange,
    pub primaries: ColorPrimaries,
    pub transfer: TransferFunction,
}

impl FrameColor {
    /// Every video surface is normalized into sRGB: BT.709 primaries, sRGB
    /// transfer. It is the space the UI already composites in, so choosing
    /// anything else would mean converting every other element instead.
    pub const OUTPUT_PRIMARIES: ColorPrimaries = ColorPrimaries::Bt709;
    /// See [`Self::OUTPUT_PRIMARIES`].
    pub const OUTPUT_TRANSFER: TransferFunction = TransferFunction::Srgb;

    /// Whether the samples are already in the output space, so the transfer
    /// and gamut halves of the conversion are both the identity.
    ///
    /// True for the canonical profile and for every source that signals
    /// nothing, which is most of them -- so this is the fast path rather than
    /// an optimization for a corner.
    pub fn is_output_space(&self) -> bool {
        self.primaries == Self::OUTPUT_PRIMARIES && self.transfer == Self::OUTPUT_TRANSFER
    }

    /// Column-major, taking normalized `(Y, Cb, Cr, 1)` -- what sampling three
    /// `R8Unorm` planes yields -- to non-linear R'G'B' in the *source* space.
    /// The result is encoded colour, in the source's own primaries.
    pub fn yuv_conversion_matrix(&self) -> [f32; 16] {
        convert::yuv_conversion_matrix(self.matrix, self.range)
    }

    /// 3x3 column-major, taking linear RGB in the source's primaries to linear
    /// RGB in [`Self::OUTPUT_PRIMARIES`].
    ///
    /// [`ColorPrimaries::Bt601`] combines H.273 primaries 5 (the 625-line PAL
    /// set) and 6 (the 525-line NTSC set). It returns the identity because the
    /// engine's colour model does not retain that distinction.
    /// Over a uniform sample of encoded colours, against the truth for SMPTE
    /// 170M content: ignoring primaries costs 4.4 levels of mean error, and
    /// applying the 625-line set's matrix costs 6.9. Guessing is worse than
    /// not guessing, so the engine does not guess -- and says so, rather than
    /// leaving a reader to assume the case was missed. Separate conversion
    /// matrices would require separate variants in the engine's colour model.
    ///
    /// BT.2020 has no such ambiguity and is not close to the output space:
    /// ignoring it costs 19.9 levels of mean error and 167 at worst.
    pub fn gamut_conversion_matrix(&self) -> [f32; 9] {
        convert::gamut_conversion_matrix(self.primaries)
    }

    /// The source's curve as `(a, b, g, k)`, the parameters
    /// `wgpu::ExternalTextureTransferFunction` publishes:
    /// `encoded = k * linear` below `b`, and `a * linear^(1/g) - (a - 1)`
    /// at or above it. A presenter applies the *inverse* to reach linear.
    pub fn src_transfer_function(&self) -> [f32; 4] {
        convert::transfer_parameters(self.transfer)
    }

    /// [`Self::OUTPUT_TRANSFER`]'s parameters, in the same form.
    ///
    /// Constant, and the presenter does not upload it: a render target in an
    /// sRGB format encodes on write, so the framebuffer is what applies this.
    /// It is published anyway because it is half of what makes the source
    /// curve meaningful, and because an `ExternalTexture` would carry both.
    pub fn dst_transfer_function(&self) -> [f32; 4] {
        convert::transfer_parameters(Self::OUTPUT_TRANSFER)
    }
}

/// A single decoded frame: planar pixel data, the colour metadata needed to
/// interpret it, and presentation timing.
///
/// `#[non_exhaustive]` still, because a decoder may yet learn something about
/// a frame that nothing here records.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct VideoFrame {
    pub payload: FramePayload,
    pub width: u32,
    pub height: u32,
    pub color: FrameColor,
    /// How the coded picture is meant to be seen: rotation, mirroring, the
    /// crop that trims coded padding, and non-square pixels. Identity when the
    /// container states none of them.
    pub geometry: DisplayGeometry,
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
    /// The defaults are what every decoder already reaches for when a
    /// container signals nothing: BT.709 matrix and primaries, limited range,
    /// and the sRGB curve -- which together are the output space, so a frame
    /// that says nothing about its colour is presented untouched. The geometry
    /// defaults the same way, to the identity that shows the coded picture as
    /// it is.
    pub fn new(payload: FramePayload, width: u32, height: u32) -> Self {
        Self {
            payload,
            width,
            height,
            color: FrameColor::default(),
            geometry: DisplayGeometry::default(),
            pts: 0.0,
            duration: 0.0,
        }
    }

    /// Convert to tightly packed RGBA8 in the output space,
    /// `width * height * 4` bytes.
    ///
    /// **Coded pixels, with [`Self::geometry`] not applied.** Rotation and
    /// crop could be, but a non-square pixel aspect ratio could not without
    /// resampling the picture, and a converter that honoured three of the four
    /// would be worse than one that honours none: a caller could not tell from
    /// the result which it had got. Presentation applies all four in the
    /// sampler, for free, which is the reason they are carried as an affine.
    ///
    /// For the paths that want pixels on the CPU and always will: the editor's
    /// poster frames and thumbnails. **Playback does not call this** -- it
    /// uploads the planes untouched and converts per fragment from the same
    /// [`FrameColor`], which is why a full-frame colour conversion no longer
    /// runs once per frame per surface. That the two share the description
    /// rather than each deriving one is what keeps a thumbnail and the picture
    /// it is a thumbnail of the same colour.
    /// Materialize tightly packed CPU 8-bit 4:2:0 planar pixels, performing a
    /// blocking GPU readback when the frame lives on the device.
    pub fn to_yuv420_planes(&self) -> Result<Yuv420Planes, PlaneError> {
        match &self.payload {
            FramePayload::Yuv420Planar(planes) => Ok(planes.clone()),
            FramePayload::GpuNv12(gpu) => {
                validate_nv12_dimensions(self.width, self.height)?;
                let (y, uv) = acacia_gpu::read_exchange_nv12(&gpu.consumer, &gpu.frame)
                    .map_err(|error| PlaneError::Readback(error.to_string()))?;
                convert::yuv420_from_nv12_bytes(
                    y,
                    &uv,
                    self.width,
                    self.height,
                    gpu.frame.width as usize,
                    gpu.frame.width.div_ceil(2) as usize,
                )
            }
        }
    }

    pub fn to_rgba8(&self) -> Result<Vec<u8>, PlaneError> {
        match &self.payload {
            FramePayload::Yuv420Planar(planes) => convert::yuv420_to_rgba8(planes, self.width, self.height, self.color),
            FramePayload::GpuNv12(_) => {
                let planes = self.to_yuv420_planes()?;
                convert::yuv420_to_rgba8(&planes, self.width, self.height, self.color)
            }
        }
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
    SourceUnavailable(String),
    /// The engine is already decoding as much video as it will. Raised by
    /// [`budget`], never by a backend: the media is fine and the device can
    /// decode it, there is just no room left to open another one.
    #[error("video decode budget is full: {0}")]
    Capacity(String),
    /// The video work was asked to stop and did. A backend may observe an
    /// interrupt handle, while an importer may observe the deadline its caller
    /// supplied; inside the work both mean that the current run must end.
    ///
    /// It never reaches a game, which is why it maps onto the decode category
    /// rather than earning one of its own: production interrupts come from
    /// teardown, which has already dropped the channel the report would arrive
    /// on, and an importer replaces a deadline expiry with the author-facing
    /// budget error it can explain. Backend conformance may observe it directly
    /// and then reuse the decoder; acknowledgement makes that next operation
    /// independent.
    #[error("video decode was interrupted")]
    Interrupted,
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
            Self::SourceUnavailable(_) => Category::Source,
            Self::Capacity(_) => Category::Capacity,
            Self::Interrupted => Category::Decode,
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
pub(crate) fn open_canonical(source: Arc<dyn crate::source::VideoSource>) -> Result<Box<dyn VideoDecoder>, VideoError> {
    registry::DecodeBackend::open(
        &av1::Av1Backend,
        source,
        registry::DecodeOptions {
            // Threads stay at the default one: this path probes a clip and
            // opens no playback worker, so it is not on a surface's budget.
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
    REGISTRY
        .get_or_init(build_default_registry)
        .as_ref()
        .map_err(|error| VideoError::Unsupported(error.clone()))
}

static REGISTRY: OnceLock<Result<registry::BackendRegistry, String>> = OnceLock::new();

/// Hardware backends this host linked, in preference order.
static INSTALLED: OnceLock<Vec<Arc<dyn registry::DecodeBackend>>> = OnceLock::new();

/// Offer this process's hardware decoders to the registry.
///
/// Every hardware backend lives in a crate that depends on this one, so the
/// registry cannot name them and a host that links them is the only code that
/// can. Installing one is therefore the act by which a host states that
/// backend's conformance ran on this class of device, which is why an
/// installed backend is enabled rather than left switched off pending
/// evidence: the evidence is what the caller is asserting.
///
/// Order is preference order, and the software backend always follows, so a
/// backend that declines a clip falls through to rav1d rather than to nothing.
///
/// Both ways of getting this wrong are errors rather than silence. Installing
/// twice contradicts the first list, and installing after something has
/// already opened a clip means that clip chose from a registry these backends
/// were not in. A backend that quietly failed to install would surface as a
/// machine mysteriously on the software path, which is the one question the
/// selection record exists to answer. The late check can also report a list
/// that did in fact take effect, on a host that installs while another thread
/// is opening its first clip; it is written to err towards reporting rather
/// than towards missing a real ordering fault.
pub fn install_backends(backends: Vec<Arc<dyn registry::DecodeBackend>>) -> Result<(), VideoError> {
    INSTALLED.set(backends).map_err(|_| {
        VideoError::Unsupported(
            "decode backends were installed twice, and the second list contradicts the first".into(),
        )
    })?;
    if REGISTRY.get().is_some() {
        return Err(VideoError::Unsupported(
            "decode backends were installed after the registry was built, so a clip is already \
             open on a registry these backends were not in"
                .into(),
        ));
    }
    Ok(())
}

fn build_default_registry() -> Result<registry::BackendRegistry, String> {
    let mut backends: Vec<Arc<dyn registry::DecodeBackend>> = INSTALLED.get().cloned().unwrap_or_default();
    // The software AV1 decoder is on by default. The policy's off-by-default
    // rule exists for hardware backends whose conformance suite has not run on
    // that class of device; this one has no device to be unproven on.
    let mut policy = registry::BackendPolicy::default().enable(registry::BackendId::Av1Software);
    for backend in &backends {
        policy = policy.enable(backend.id());
    }
    // Last, because the registry requires its one terminal backend there: it
    // is the answer when every backend ahead of it has declined.
    backends.push(Arc::new(av1::Av1Backend) as Arc<dyn registry::DecodeBackend>);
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

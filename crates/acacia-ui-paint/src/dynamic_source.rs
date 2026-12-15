//! Images a package produces per frame instead of loading from the catalog.
//!
//! A static UI image is a catalog key: paint asks the asset server for it once
//! and keeps the texture. A *dynamic* source has no catalog key at all -- a
//! video decoder, a render target, a camera feed -- and its owner hands paint
//! new pixels whenever it has them. This module is the contract between the
//! two: the owner registers a source against one mounted element, submits
//! frames it already holds, and paint decides whether each one is admissible.
//!
//! Registration is CPU-only and lives here; the texture and bind group a frame
//! lands in live in [`crate::UIGpuBuffers`]. Keeping the two apart means a
//! world with no GPU can still register sources, paint them into a draw list,
//! and retire them.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;
use acacia_ui_api::UiElementId;
use acacia_window::WindowId;

mod pump;

pub use pump::{UIDynamicFramePump, UIDynamicFramePumps, UIDynamicFrameSink};

/// Which dynamic source a draw refers to.
///
/// The window is part of the identity because a source's texture belongs to
/// the device its window presents on; the element is the mounted handle its
/// owner was given, so a remount produces a different source and a frame for
/// the retired one can never land on the element that replaced it.
#[derive(Clone, Copy, Debug)]
pub struct UIDynamicSourceId {
    pub window: WindowId,
    pub element: UiElementId,
}

impl UIDynamicSourceId {
    /// The source one mounted element owns on `window`.
    pub fn new(window: WindowId, element: UiElementId) -> Self {
        Self { window, element }
    }
}

// `UiElementId` is an ABI record and carries a reserved field that is always
// zero, so identity is the two fields that name the occupant.
impl PartialEq for UIDynamicSourceId {
    fn eq(&self, other: &Self) -> bool {
        self.window == other.window
            && self.element.slot == other.element.slot
            && self.element.generation == other.element.generation
    }
}

impl Eq for UIDynamicSourceId {}

impl Hash for UIDynamicSourceId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.element.slot.hash(state);
        self.element.generation.hash(state);
    }
}

/// How a dynamic source's pixels are laid out.
///
/// Planar and packed sources share registration and retirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UIDynamicSourceFormat {
    /// Eight bits per channel, sRGB-encoded, tightly packed rows.
    Rgba8,
    /// Three eight-bit planes with 4:2:0 chroma subsampling.
    Yuv420Planar,
    /// Two-plane NV12 texture on the device (R8 luma, Rg8 interleaved chroma).
    Nv12,
    /// A texture its producer rendered on paint's device, sampled where it
    /// is. Its pixels are opaque or carry straight alpha, as an `Rgba8`
    /// frame's do: paint blends every image the same way.
    Texture,
}

impl UIDynamicSourceFormat {
    /// How many bytes one frame of `width` by `height` occupies. A texture
    /// stays on the device and occupies none.
    pub fn frame_bytes(self, width: u32, height: u32) -> usize {
        match self {
            Self::Rgba8 => (width as usize).saturating_mul(height as usize).saturating_mul(4),
            Self::Yuv420Planar => (width as usize).saturating_mul(height as usize).saturating_add(
                (width.div_ceil(2) as usize)
                    .saturating_mul(height.div_ceil(2) as usize)
                    .saturating_mul(2),
            ),
            Self::Nv12 | Self::Texture => 0,
        }
    }
}

/// One frame an owner offers a dynamic source.
///
/// The payload is borrowed from wherever the owner already holds it, so offering
/// a frame copies nothing. `revision` is the owner's own counter: paint skips
/// a submit whose revision it already uploaded, which is what makes calling
/// this every frame free for a source that has not produced a new frame.
pub struct UIDynamicFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub revision: u64,
    pub payload: UIDynamicFramePayload<'a>,
}

#[derive(Clone, Copy)]
pub enum UIDynamicFramePayload<'a> {
    Rgba8(&'a [u8]),
    Yuv420Planar(UIDynamicPlanarFrame<'a>),
    Nv12(UIDynamicNv12Frame<'a>),
    Texture(UIDynamicTextureFrame<'a>),
}

/// An NV12 GPU frame published through a two-plane texture exchange, paired
/// with the same color and sample transforms used for planar YUV frames.
#[derive(Clone, Copy)]
pub struct UIDynamicNv12Frame<'a> {
    pub frame: &'a acacia_gpu::ExchangeFrame,
    /// Told which submission sampled the frame, so the producer can write
    /// its slot again.
    pub consumer: &'a acacia_gpu::TextureConsumer,
    pub yuv_conversion_matrix: [f32; 16],
    pub gamut_conversion_matrix: [f32; 9],
    pub src_transfer_function: [f32; 4],
    pub sample_transform: [f32; 6],
}

/// A frame its producer published through a texture exchange.
#[derive(Clone, Copy)]
pub struct UIDynamicTextureFrame<'a> {
    pub frame: &'a acacia_gpu::ExchangeFrame,
    /// Told which submission sampled the frame, so the producer can write
    /// its slot again.
    pub consumer: &'a acacia_gpu::TextureConsumer,
}

#[derive(Clone, Copy)]
pub struct UIDynamicPlanarFrame<'a> {
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub y_stride: usize,
    pub uv_stride: usize,
    pub yuv_conversion_matrix: [f32; 16],
    pub gamut_conversion_matrix: [f32; 9],
    pub src_transfer_function: [f32; 4],
    pub sample_transform: [f32; 6],
}

/// Why paint did not take a frame.
#[derive(Debug)]
pub enum UiDynamicSourceRefusal {
    /// No source is registered under this identity. Either it was never
    /// attached, or the element it belonged to has been unmounted.
    Unregistered,
    /// A frame with no pixels in it.
    ZeroSized,
    /// The pixel count disagrees with the dimensions and the source's format.
    PixelCountMismatch {
        expected: usize,
        found: usize,
    },
    FormatMismatch,
    InvalidPlane {
        plane: &'static str,
    },
    NonFiniteTransform,
    /// A texture made on another device than the one paint draws with.
    ForeignDevice,
    /// A texture paint cannot sample as an image: only sRGB-encoded eight-bit
    /// color decodes to what the image shader blends.
    UnsupportedFormat(acacia_rhi::TextureFormat),
    /// A texture whose size disagrees with the frame's dimensions.
    SizeMismatch {
        declared: [u32; 2],
        found: [u32; 2],
    },
    /// The device refused the texture or the upload.
    Gpu(acacia_gpu::GpuError),
}

impl std::fmt::Display for UiDynamicSourceRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unregistered => write!(f, "no dynamic image source is registered under this id"),
            Self::ZeroSized => write!(f, "a dynamic frame must have a non-zero width and height"),
            Self::PixelCountMismatch { expected, found } => write!(
                f,
                "a dynamic frame of these dimensions holds {expected} bytes, but {found} were given"
            ),
            Self::Gpu(error) => write!(f, "the device refused the dynamic frame: {error}"),
            Self::FormatMismatch => {
                write!(f, "the frame payload differs from its registered format")
            }
            Self::InvalidPlane { plane } => {
                write!(f, "the {plane} plane cannot supply its declared rows")
            }
            Self::NonFiniteTransform => {
                write!(f, "the frame has a non-finite color or sample transform")
            }
            Self::ForeignDevice => {
                write!(f, "the frame's texture belongs to another device")
            }
            Self::UnsupportedFormat(format) => {
                write!(f, "a {format:?} texture cannot be sampled as an image")
            }
            Self::SizeMismatch { declared, found } => write!(
                f,
                "a frame declared as {}x{} has a {}x{} texture",
                declared[0], declared[1], found[0], found[1]
            ),
        }
    }
}

impl std::error::Error for UiDynamicSourceRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Gpu(error) => Some(error),
            _ => None,
        }
    }
}

/// Every dynamic image source this world has live.
///
/// Registration is what makes a source drawable: paint refuses a frame for an
/// unregistered identity, and the GPU cache drops the texture of one that is
/// no longer here. Nothing in this registry touches a device, so it is present
/// and meaningful in a world assembled without one.
#[derive(Debug, Default)]
pub struct UIDynamicImageSources {
    sources: HashMap<UIDynamicSourceId, UIDynamicSourceFormat>,
}

impl Resource for UIDynamicImageSources {}

impl UIDynamicImageSources {
    /// A world with no dynamic sources.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `id` as a source of `format`, reporting whether it is new.
    pub fn register(&mut self, id: UIDynamicSourceId, format: UIDynamicSourceFormat) -> bool {
        self.sources.insert(id, format).is_none()
    }

    /// Retire `id`, reporting whether it was registered.
    pub fn unregister(&mut self, id: UIDynamicSourceId) -> bool {
        self.sources.remove(&id).is_some()
    }

    /// The format `id` produces, when it is registered.
    pub fn format(&self, id: UIDynamicSourceId) -> Option<UIDynamicSourceFormat> {
        self.sources.get(&id).copied()
    }

    /// Whether `id` is registered.
    pub fn contains(&self, id: UIDynamicSourceId) -> bool {
        self.sources.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// Keep only the sources `keep` answers for, retiring the rest.
    ///
    /// This is how a source outlives nothing: the owner of the elements decides
    /// which identities are still live, and everything else stops being
    /// drawable here and loses its GPU objects at the next upload.
    pub fn retain<F: FnMut(UIDynamicSourceId) -> bool>(&mut self, mut keep: F) {
        self.sources.retain(|id, _| keep(*id));
    }

    /// Every registered source.
    pub fn iter(&self) -> impl Iterator<Item = (UIDynamicSourceId, UIDynamicSourceFormat)> + '_ {
        self.sources.iter().map(|(id, format)| (*id, *format))
    }

    /// Decide whether `frame` may be taken for `id`, reporting the format it
    /// must be uploaded as.
    ///
    /// Everything a CPU can settle is settled here and nowhere else: the
    /// identity must be registered, the frame must have pixels, and its byte
    /// count must agree with its dimensions and the source's format. A
    /// texture must instead be one paint can sample, at the frame's size. The
    /// device is only reached once a frame has passed all of them, so an owner
    /// gets the same refusal in a world assembled without one.
    pub fn admit(
        &self,
        id: UIDynamicSourceId,
        frame: &UIDynamicFrame<'_>,
    ) -> Result<UIDynamicSourceFormat, UiDynamicSourceRefusal> {
        let Some(format) = self.format(id) else {
            return Err(UiDynamicSourceRefusal::Unregistered);
        };
        if frame.width == 0 || frame.height == 0 {
            return Err(UiDynamicSourceRefusal::ZeroSized);
        }
        match (format, frame.payload) {
            (UIDynamicSourceFormat::Rgba8, UIDynamicFramePayload::Rgba8(pixels)) => {
                let expected = (frame.width as usize)
                    .saturating_mul(frame.height as usize)
                    .saturating_mul(4);
                if pixels.len() != expected {
                    return Err(UiDynamicSourceRefusal::PixelCountMismatch {
                        expected,
                        found: pixels.len(),
                    });
                }
            }
            (UIDynamicSourceFormat::Yuv420Planar, UIDynamicFramePayload::Yuv420Planar(planes)) => {
                let cw = frame.width.div_ceil(2);
                let ch = frame.height.div_ceil(2);
                for (plane, bytes, stride, width, height) in [
                    ("Y", planes.y, planes.y_stride, frame.width, frame.height),
                    ("U", planes.u, planes.uv_stride, cw, ch),
                    ("V", planes.v, planes.uv_stride, cw, ch),
                ] {
                    let required = (height as usize - 1)
                        .checked_mul(stride)
                        .and_then(|prefix| prefix.checked_add(width as usize));
                    if stride < width as usize
                        || u32::try_from(stride).is_err()
                        || required.is_none_or(|required| bytes.len() < required)
                    {
                        return Err(UiDynamicSourceRefusal::InvalidPlane { plane });
                    }
                }
                if !transforms_are_finite(
                    &planes.yuv_conversion_matrix,
                    &planes.gamut_conversion_matrix,
                    &planes.src_transfer_function,
                    &planes.sample_transform,
                ) {
                    return Err(UiDynamicSourceRefusal::NonFiniteTransform);
                }
            }
            (UIDynamicSourceFormat::Nv12, UIDynamicFramePayload::Nv12(nv12)) => {
                let texture = &nv12.frame.texture;
                admit_nv12_metadata(
                    texture.format(),
                    matches!(nv12.frame.view, acacia_gpu::ExchangeView::TwoPlane { .. }),
                    [texture.width(), texture.height()],
                    [frame.width, frame.height],
                    &nv12.yuv_conversion_matrix,
                    &nv12.gamut_conversion_matrix,
                    &nv12.src_transfer_function,
                    &nv12.sample_transform,
                )?;
            }
            (UIDynamicSourceFormat::Texture, UIDynamicFramePayload::Texture(texture)) => {
                let frame_tex = &texture.frame.texture;
                let format = frame_tex.format();
                if !matches!(
                    format,
                    acacia_rhi::TextureFormat::Rgba8UnormSrgb | acacia_rhi::TextureFormat::Bgra8UnormSrgb
                ) || texture.frame.view.whole().is_none()
                {
                    return Err(UiDynamicSourceRefusal::UnsupportedFormat(format));
                }
                let found = [frame_tex.width(), frame_tex.height()];
                if found != [frame.width, frame.height] {
                    return Err(UiDynamicSourceRefusal::SizeMismatch {
                        declared: [frame.width, frame.height],
                        found,
                    });
                }
            }
            _ => return Err(UiDynamicSourceRefusal::FormatMismatch),
        }
        Ok(format)
    }
}

#[allow(clippy::too_many_arguments)]
fn admit_nv12_metadata(
    format: acacia_rhi::TextureFormat,
    is_two_plane: bool,
    found: [u32; 2],
    declared: [u32; 2],
    yuv: &[f32; 16],
    gamut: &[f32; 9],
    transfer: &[f32; 4],
    sample: &[f32; 6],
) -> Result<(), UiDynamicSourceRefusal> {
    if format != acacia_rhi::TextureFormat::Nv12 || !is_two_plane {
        return Err(UiDynamicSourceRefusal::UnsupportedFormat(format));
    }
    if found != declared {
        return Err(UiDynamicSourceRefusal::SizeMismatch { declared, found });
    }
    if !transforms_are_finite(yuv, gamut, transfer, sample) {
        return Err(UiDynamicSourceRefusal::NonFiniteTransform);
    }
    Ok(())
}

fn transforms_are_finite(yuv: &[f32; 16], gamut: &[f32; 9], transfer: &[f32; 4], sample: &[f32; 6]) -> bool {
    yuv.iter()
        .chain(gamut.iter())
        .chain(transfer.iter())
        .chain(sample.iter())
        .all(|value| value.is_finite())
}

#[cfg(test)]
#[path = "tests/dynamic_source/mod.rs"]
mod tests;

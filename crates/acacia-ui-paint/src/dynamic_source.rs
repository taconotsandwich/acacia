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
//! lands in live in [`crate::UiGpuBuffers`]. Keeping the two apart means a
//! world with no GPU can still register sources, paint them into a draw list,
//! and retire them.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;
use acacia_ui_api::UiElementId;
use acacia_window::WindowId;

mod pump;

pub use pump::{UiDynamicFramePump, UiDynamicFramePumps, UiDynamicFrameSink};

/// Which dynamic source a draw refers to.
///
/// The window is part of the identity because a source's texture belongs to
/// the device its window presents on; the element is the mounted handle its
/// owner was given, so a remount produces a different source and a frame for
/// the retired one can never land on the element that replaced it.
#[derive(Clone, Copy, Debug)]
pub struct UiDynamicSourceId {
    pub window: WindowId,
    pub element: UiElementId,
}

impl UiDynamicSourceId {
    /// The source one mounted element owns on `window`.
    pub fn new(window: WindowId, element: UiElementId) -> Self {
        Self { window, element }
    }
}

// `UiElementId` is an ABI record and carries a reserved field that is always
// zero, so identity is the two fields that name the occupant.
impl PartialEq for UiDynamicSourceId {
    fn eq(&self, other: &Self) -> bool {
        self.window == other.window
            && self.element.slot == other.element.slot
            && self.element.generation == other.element.generation
    }
}

impl Eq for UiDynamicSourceId {}

impl Hash for UiDynamicSourceId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.element.slot.hash(state);
        self.element.generation.hash(state);
    }
}

/// How a dynamic source's pixels are laid out.
///
/// One variant today. A source that presents planar or compressed frames adds
/// a variant here rather than a second registry beside this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiDynamicSourceFormat {
    /// Eight bits per channel, sRGB-encoded, tightly packed rows.
    Rgba8,
}

impl UiDynamicSourceFormat {
    /// How many bytes one frame of `width` by `height` occupies.
    pub fn frame_bytes(self, width: u32, height: u32) -> usize {
        match self {
            Self::Rgba8 => width as usize * height as usize * 4,
        }
    }
}

/// One frame an owner offers a dynamic source.
///
/// `pixels` is borrowed from wherever the owner already holds it, so offering
/// a frame copies nothing. `revision` is the owner's own counter: paint skips
/// a submit whose revision it already uploaded, which is what makes calling
/// this every frame free for a source that has not produced a new frame.
pub struct UiDynamicFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub revision: u64,
    pub pixels: &'a [u8],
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
    PixelCountMismatch { expected: usize, found: usize },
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
pub struct UiDynamicImageSources {
    sources: HashMap<UiDynamicSourceId, UiDynamicSourceFormat>,
}

impl Resource for UiDynamicImageSources {}

impl UiDynamicImageSources {
    /// A world with no dynamic sources.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `id` as a source of `format`, reporting whether it is new.
    pub fn register(&mut self, id: UiDynamicSourceId, format: UiDynamicSourceFormat) -> bool {
        self.sources.insert(id, format).is_none()
    }

    /// Retire `id`, reporting whether it was registered.
    pub fn unregister(&mut self, id: UiDynamicSourceId) -> bool {
        self.sources.remove(&id).is_some()
    }

    /// The format `id` produces, when it is registered.
    pub fn format(&self, id: UiDynamicSourceId) -> Option<UiDynamicSourceFormat> {
        self.sources.get(&id).copied()
    }

    /// Whether `id` is registered.
    pub fn contains(&self, id: UiDynamicSourceId) -> bool {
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
    pub fn retain<F: FnMut(UiDynamicSourceId) -> bool>(&mut self, mut keep: F) {
        self.sources.retain(|id, _| keep(*id));
    }

    /// Every registered source.
    pub fn iter(&self) -> impl Iterator<Item = (UiDynamicSourceId, UiDynamicSourceFormat)> + '_ {
        self.sources.iter().map(|(id, format)| (*id, *format))
    }

    /// Decide whether `frame` may be taken for `id`, reporting the format it
    /// must be uploaded as.
    ///
    /// Everything a CPU can settle is settled here and nowhere else: the
    /// identity must be registered, the frame must have pixels, and its byte
    /// count must agree with its dimensions and the source's format. The
    /// device is only reached once a frame has passed all three, so an owner
    /// gets the same refusal in a world assembled without one.
    pub fn admit(
        &self,
        id: UiDynamicSourceId,
        frame: &UiDynamicFrame<'_>,
    ) -> Result<UiDynamicSourceFormat, UiDynamicSourceRefusal> {
        let Some(format) = self.format(id) else {
            return Err(UiDynamicSourceRefusal::Unregistered);
        };
        if frame.width == 0 || frame.height == 0 {
            return Err(UiDynamicSourceRefusal::ZeroSized);
        }
        let expected = format.frame_bytes(frame.width, frame.height);
        if frame.pixels.len() != expected {
            return Err(UiDynamicSourceRefusal::PixelCountMismatch {
                expected,
                found: frame.pixels.len(),
            });
        }
        Ok(format)
    }
}

#[cfg(test)]
#[path = "tests/dynamic_source/mod.rs"]
mod tests;

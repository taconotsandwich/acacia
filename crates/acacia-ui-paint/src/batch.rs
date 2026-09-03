use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::instance::{
    UiGradientDrawInstance, UiImageDrawInstance, UiImageSampler, UiImageSource, UiRectInstance,
    UiShadowInstance, UiTextInstance,
};

/// What a draw list reports for the primary window before anything has told it
/// otherwise.
pub const DEFAULT_PRIMARY_WINDOW_SIZE: [f32; 2] = [1920.0, 1080.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchKind {
    Rect,
    Text,
    Shadow,
    Image,
}

/// Source-space slice metadata for a nine-slice (`border-image`) image batch.
///
/// A nine-slice batch always carries exactly nine image instances in row-major
/// order (`[top-left, top-center, top-right, mid-left, center, mid-right,
/// bottom-left, bottom-center, bottom-right]`). Their destination rects are
/// baked at paint time; the source UV sub-rects are finalized at GPU-upload time
/// from this descriptor plus the resolved atlas rect and the source image's
/// natural pixel size (which is only known once the image is loaded).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NineSliceSource {
    /// Slice insets `[top, right, bottom, left]`. Interpreted as source pixels
    /// unless the matching `percent` flag is set, in which case it is a
    /// percentage (0-100) of the source image's size along that axis.
    pub slices: [f32; 4],
    /// Whether each of `slices` is a percentage rather than a pixel count.
    pub percent: [bool; 4],
}

#[derive(Debug, Clone)]
pub struct UiBatch {
    pub kind: BatchKind,
    pub instance_start: u32,
    pub instance_count: u32,
    pub scissor: Option<[u32; 4]>,
    /// Where an `Image` batch's pixels come from: a catalog key, or the
    /// dynamic source one mounted element owns. `None` for non-image batches.
    pub image_source: Option<UiImageSource>,
    /// How an `Image` batch filters those pixels. The sampler is bound with the
    /// texture, so two elements sampling one source differently are two
    /// batches; every other batch kind leaves this at its default and ignores
    /// it.
    pub image_sampler: UiImageSampler,
}

#[derive(Clone)]
pub struct UiDrawList {
    pub batches: Vec<UiBatch>,
    pub rect_instances: Vec<UiRectInstance>,
    pub text_instances: Vec<UiTextInstance>,
    pub shadow_instances: Vec<UiShadowInstance>,
    pub image_instances: Vec<UiImageDrawInstance>,
    /// Gradient quads, each naming the ramp row it samples and the colour line
    /// it samples along. They are their own list because a gradient carries
    /// geometry no other primitive has and samples a texture the UI rasterized
    /// for itself rather than one the catalog loaded.
    pub gradient_instances: Vec<UiGradientDrawInstance>,
    /// Nine-slice source descriptors, keyed by the index into `batches` of the
    /// owning `Image` batch. Only nine-slice batches appear here; plain image
    /// batches (a single full-image quad) are absent and use the resolved atlas
    /// rect directly.
    pub nine_slice: HashMap<usize, NineSliceSource>,
    /// The primary window's logical size as the frame that built this list saw
    /// it. The screen view matrix every overlay batch samples is built from it,
    /// so it travels with the list rather than being read back out of the UI.
    pub primary_window_size: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct UiCanvasDrawEntry {
    pub entity: acacia_core::Entity,
    pub target_window: acacia_window::WindowId,
    pub sort_order: i32,
    pub target_camera: Option<acacia_core::Entity>,
    pub world_placement: Option<acacia_core::Entity>,
    pub view_index: u32,
    pub layout_size: [f32; 2],
    pub screen_rect: Option<[i32; 4]>,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    pub batch_start: usize,
    pub batch_count: usize,
}

pub struct UiOverlayDrawList {
    pub entries: Vec<UiCanvasDrawEntry>,
}

impl Resource for UiOverlayDrawList {}

impl UiOverlayDrawList {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl Default for UiOverlayDrawList {
    fn default() -> Self {
        Self::new()
    }
}

pub struct UiScreenCameraDrawList {
    pub entries: Vec<UiCanvasDrawEntry>,
}

impl Resource for UiScreenCameraDrawList {}

impl UiScreenCameraDrawList {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl Default for UiScreenCameraDrawList {
    fn default() -> Self {
        Self::new()
    }
}

pub struct UiWorldSpaceDrawList {
    pub entries: Vec<UiCanvasDrawEntry>,
}

impl Resource for UiWorldSpaceDrawList {}

impl UiWorldSpaceDrawList {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl Default for UiWorldSpaceDrawList {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for UiDrawList {}

impl UiDrawList {
    pub fn new() -> Self {
        Self {
            batches: Vec::new(),
            rect_instances: Vec::new(),
            text_instances: Vec::new(),
            shadow_instances: Vec::new(),
            image_instances: Vec::new(),
            gradient_instances: Vec::new(),
            nine_slice: HashMap::new(),
            primary_window_size: DEFAULT_PRIMARY_WINDOW_SIZE,
        }
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.rect_instances.clear();
        self.text_instances.clear();
        self.shadow_instances.clear();
        self.image_instances.clear();
        self.gradient_instances.clear();
        self.nine_slice.clear();
        self.primary_window_size = DEFAULT_PRIMARY_WINDOW_SIZE;
    }
}

impl Default for UiDrawList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/batch/mod.rs"]
mod tests;

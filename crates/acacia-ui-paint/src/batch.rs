use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::instance::{UiRectInstance, UiShadowInstance, UiTextInstance};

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
    /// Source key for `Image` batches. For static background images this is the
    /// image path; for a `<Video>` surface it is the `video:<n>` sentinel (see
    /// `UiGpuBuffers::image_bind_group`). `None` for non-image batches.
    pub image_key: Option<String>,
}

#[derive(Clone)]
pub struct UiDrawList {
    pub batches: Vec<UiBatch>,
    pub rect_instances: Vec<UiRectInstance>,
    pub text_instances: Vec<UiTextInstance>,
    pub shadow_instances: Vec<UiShadowInstance>,
    pub image_instances: Vec<UiTextInstance>,
    /// Nine-slice source descriptors, keyed by the index into `batches` of the
    /// owning `Image` batch. Only nine-slice batches appear here; plain image
    /// batches (a single full-image quad) are absent and use the resolved atlas
    /// rect directly.
    pub nine_slice: HashMap<usize, NineSliceSource>,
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
            nine_slice: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.rect_instances.clear();
        self.text_instances.clear();
        self.shadow_instances.clear();
        self.image_instances.clear();
        self.nine_slice.clear();
    }
}

impl Default for UiDrawList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_draw_list_is_empty() {
        let list = UiDrawList::new();
        assert!(list.batches.is_empty());
        assert!(list.rect_instances.is_empty());
        assert!(list.text_instances.is_empty());
        assert!(list.shadow_instances.is_empty());
        assert!(list.image_instances.is_empty());
    }

    #[test]
    fn clear_resets_draw_list() {
        let mut list = UiDrawList::new();
        list.batches.push(UiBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: 1,
            scissor: None,
            image_key: None,
        });
        list.rect_instances
            .push(UiRectInstance::solid([0.0, 0.0], [10.0, 10.0], [1.0; 4]));
        list.clear();
        assert!(list.batches.is_empty());
        assert!(list.rect_instances.is_empty());
    }
}

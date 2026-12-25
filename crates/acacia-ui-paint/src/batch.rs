use acacia_ecs::Resource;
use std::collections::HashMap;

use acacia_ui_api::UIImageSampler;

use crate::clip::{ClipId, ClipTree};
use crate::instance::{
    UIGradientDrawInstance, UIGradientStopGpu, UIImageDrawInstance, UIImageSource, UIRectInstance, UIShadowInstance,
    UITextInstance,
};
use crate::layer::UILayerTree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchKind {
    Rect,
    /// Triangle-list vertices of stroked paths. Ranges count vertices.
    Path,
    Text,
    Shadow,
    Image,
    /// A run of analytic gradient quads reading stops from `gradient_stops`.
    Gradient,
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
pub struct UIBatch {
    pub kind: BatchKind,
    pub instance_start: u32,
    pub instance_count: u32,
    /// The clip this batch is drawn under, naming a node of the owning draw
    /// list's [`ClipTree`]. The rectangle it comes to is read from there rather
    /// than carried here, so nested clipping is stated once for the frame.
    pub clip: ClipId,
    /// Where an `Image` batch's pixels come from: a catalog key, or the
    /// dynamic source one mounted element owns. `None` for non-image batches.
    pub image_source: Option<UIImageSource>,
    /// How an `Image` batch filters those pixels. The sampler is bound with the
    /// texture, so two elements sampling one source differently are two
    /// batches; every other batch kind leaves this at its default and ignores
    /// it.
    pub image_sampler: UIImageSampler,
    /// What maps this batch's instances out of the space they were built in,
    /// as the sixteen numbers of a 4x4 matrix column by column, or `None` when
    /// the batch draws exactly where it was built.
    ///
    /// The instances stay axis aligned and untransformed, so a box that only
    /// turns is never tessellated again; the turn is folded into the view
    /// matrix the batch samples instead, which is what `view_slot` names. A
    /// box tilted out of the plane or seen through a perspective is the same
    /// quad drawn through a matrix with a `w` row, which the GPU divides by
    /// and interpolates perspective-correct.
    pub transform: Option<[f32; 16]>,
    /// Which of its canvas's view matrices this batch samples, counted from
    /// the canvas's own first one. Slot zero is the canvas's untransformed
    /// view and is what every batch carrying no transform samples.
    pub view_slot: u32,
}

#[derive(Clone)]
pub struct UIDrawList {
    pub batches: Vec<UIBatch>,
    /// Every clip the frame's batches are drawn under, nested once here rather
    /// than intersected again per batch.
    pub clips: ClipTree,
    /// Every subtree the frame isolated into a surface of its own, nested once
    /// here. A layer names the range of `batches` it holds rather than marking
    /// each one, because a subtree is painted in one run: the range says both
    /// what the layer draws and where its surface goes back.
    pub layers: UILayerTree,
    pub rect_instances: Vec<UIRectInstance>,
    /// Optional per-side border colours and styles keyed by `rect_instances` index.
    pub rect_borders: HashMap<usize, crate::instance::UIRectBorder>,
    pub path_vertices: Vec<crate::UIPathVertex>,
    /// Indices into `path_vertices` whose colors arrived pre-linearized from
    /// legacy callers, encoded back to sRGB during GPU upload without mutating
    /// `path_vertices`.
    pub linear_path_vertices: std::collections::HashSet<usize>,
    pub text_instances: Vec<UITextInstance>,
    /// Line baselines in instance coordinates, retained until the final
    /// physical grid is known. Rect entries are text adornments only.
    pub text_baselines: HashMap<usize, f32>,
    /// SDF distance range in atlas texels per text instance when rendered as SDF.
    pub text_sdf_ranges: HashMap<usize, f32>,
    pub rect_baselines: HashMap<usize, f32>,
    pub shadow_instances: Vec<UIShadowInstance>,
    /// Optional cutout/clipping rectangles and corner radii keyed by `shadow_instances` index.
    pub shadow_extras: HashMap<usize, crate::instance::UIShadowExtra>,
    pub image_instances: Vec<UIImageDrawInstance>,
    /// Optional elliptical corner radii (`[[rx, ry]; 4]`) keyed by `image_instances`
    /// index so raster `<img>` and `background-image: url(...)` follow `border-radius`.
    pub image_corner_radii: HashMap<usize, [[f32; 2]; 4]>,
    /// Gradient quads, each naming its colour line and stop range in [`Self::gradient_stops`].
    pub gradient_instances: Vec<UIGradientDrawInstance>,
    /// Normalized sRGB gradient colour stops referenced by `gradient_instances`.
    pub gradient_stops: Vec<UIGradientStopGpu>,
    /// Nine-slice source descriptors, keyed by the index into `batches` of the
    /// owning `Image` batch. Only nine-slice batches appear here; plain image
    /// batches (a single full-image quad) are absent and use the resolved atlas
    /// rect directly.
    pub nine_slice: HashMap<usize, NineSliceSource>,
}

/// Identity of one canvas or standalone text entry within a painted frame.
/// An entity may own both, including entries with identical empty batch spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UIDrawEntryId {
    pub entity: acacia_core::Entity,
    pub view_index: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UICanvasDrawEntry {
    pub entity: acacia_core::Entity,
    pub target_window: acacia_window::WindowId,
    pub sort_layer: acacia_app::SortLayer,
    pub sort_order: acacia_app::SortOrder,
    pub target_camera: Option<acacia_core::Entity>,
    pub world_placement: Option<acacia_core::Entity>,
    /// The view matrix this canvas is drawn through. Every canvas owns one,
    /// built from `layout_size` -- the size of the window, camera viewport or
    /// world quad it was measured against -- so a canvas is projected through
    /// the surface it belongs to and never through another window's.
    pub view_index: u32,
    /// How many view matrices this canvas owns, starting at `view_index`: one
    /// for the canvas itself, and one more for each distinct transform its
    /// batches ask to be drawn through.
    pub view_count: u32,
    pub layout_size: [f32; 2],
    pub screen_rect: Option<[i32; 4]>,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    pub batch_start: usize,
    pub batch_count: usize,
}

impl UICanvasDrawEntry {
    pub fn id(&self) -> UIDrawEntryId {
        UIDrawEntryId {
            entity: self.entity,
            view_index: self.view_index,
        }
    }
}

pub struct UIOverlayDrawList {
    pub entries: Vec<UICanvasDrawEntry>,
}

impl Resource for UIOverlayDrawList {}

impl UIOverlayDrawList {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }
}

impl Default for UIOverlayDrawList {
    fn default() -> Self {
        Self::new()
    }
}

pub struct UIScreenCameraDrawList {
    pub entries: Vec<UICanvasDrawEntry>,
}

impl Resource for UIScreenCameraDrawList {}

impl UIScreenCameraDrawList {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }
}

impl Default for UIScreenCameraDrawList {
    fn default() -> Self {
        Self::new()
    }
}

pub struct UIWorldSpaceDrawList {
    pub entries: Vec<UICanvasDrawEntry>,
}

impl Resource for UIWorldSpaceDrawList {}

impl UIWorldSpaceDrawList {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }
}

impl Default for UIWorldSpaceDrawList {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for UIDrawList {}

impl UIDrawList {
    pub fn new() -> Self {
        Self {
            batches: Vec::new(),
            clips: ClipTree::new(),
            layers: UILayerTree::new(),
            rect_instances: Vec::new(),
            rect_borders: HashMap::new(),
            path_vertices: Vec::new(),
            linear_path_vertices: std::collections::HashSet::new(),
            text_instances: Vec::new(),
            text_baselines: HashMap::new(),
            text_sdf_ranges: HashMap::new(),
            rect_baselines: HashMap::new(),
            shadow_instances: Vec::new(),
            shadow_extras: HashMap::new(),
            image_instances: Vec::new(),
            image_corner_radii: HashMap::new(),
            gradient_instances: Vec::new(),
            gradient_stops: Vec::new(),
            nine_slice: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.clips.clear();
        self.layers.clear();
        self.rect_instances.clear();
        self.rect_borders.clear();
        self.path_vertices.clear();
        self.linear_path_vertices.clear();
        self.text_instances.clear();
        self.text_baselines.clear();
        self.text_sdf_ranges.clear();
        self.rect_baselines.clear();
        self.shadow_instances.clear();
        self.shadow_extras.clear();
        self.image_instances.clear();
        self.image_corner_radii.clear();
        self.gradient_instances.clear();
        self.gradient_stops.clear();
        self.nine_slice.clear();
    }

    /// The scissor rectangle `batch` is drawn with, or `None` when its clip
    /// leaves the whole target free.
    pub fn scissor(&self, batch: &UIBatch) -> Option<[u32; 4]> {
        self.clips.scissor(batch.clip)
    }
}

impl Default for UIDrawList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/batch/mod.rs"]
mod tests;

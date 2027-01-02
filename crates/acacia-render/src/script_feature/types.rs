use acacia_app::RenderLayerMask;
use acacia_core::{AssetRef, Entity};

use crate::camera::{CameraClearMode, CameraViewport};
use crate::camera_source::CameraSourceKind;
use crate::pipeline::AcaciaRenderer;

/// Narrow per-camera view exposed through [`crate::RenderGraphContext::camera`]
/// and [`crate::AcaciaRenderPipelineFrame::cameras`].
#[derive(Debug, Clone, PartialEq)]
pub struct AcaciaRenderCamera {
    entity: Option<Entity>,
    kind: Option<CameraSourceKind>,
    is_main: bool,
    viewport: CameraViewport,
    pixel_width: u32,
    pixel_height: u32,
    culling_mask: RenderLayerMask,
    is_capture: bool,
    clear_mode: CameraClearMode,
    renderer: Option<AssetRef<AcaciaRenderer>>,
}

impl AcaciaRenderCamera {
    /// Build a camera view with the given render pixel dimensions.
    pub fn new(pixel_width: u32, pixel_height: u32) -> Self {
        Self {
            entity: None,
            kind: None,
            is_main: false,
            viewport: CameraViewport::FULL,
            pixel_width,
            pixel_height,
            culling_mask: RenderLayerMask::ALL,
            is_capture: false,
            clear_mode: CameraClearMode::Sky,
            renderer: None,
        }
    }

    pub fn entity(&self) -> Option<Entity> {
        self.entity
    }

    pub fn with_entity(mut self, entity: Option<Entity>) -> Self {
        self.entity = entity;
        self
    }

    pub fn kind(&self) -> Option<CameraSourceKind> {
        self.kind
    }

    pub fn with_kind(mut self, kind: Option<CameraSourceKind>) -> Self {
        self.kind = kind;
        self
    }

    pub fn is_main(&self) -> bool {
        self.is_main
    }

    pub fn with_is_main(mut self, is_main: bool) -> Self {
        self.is_main = is_main;
        self
    }

    pub fn viewport(&self) -> CameraViewport {
        self.viewport
    }

    pub fn with_viewport(mut self, viewport: CameraViewport) -> Self {
        self.viewport = viewport;
        self
    }

    pub fn pixel_width(&self) -> u32 {
        self.pixel_width
    }

    pub fn pixel_height(&self) -> u32 {
        self.pixel_height
    }

    pub fn culling_mask(&self) -> RenderLayerMask {
        self.culling_mask
    }

    pub fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = culling_mask;
        self
    }

    pub fn is_capture(&self) -> bool {
        self.is_capture
    }

    pub fn with_is_capture(mut self, is_capture: bool) -> Self {
        self.is_capture = is_capture;
        self
    }

    pub fn clear_mode(&self) -> CameraClearMode {
        self.clear_mode
    }

    pub fn with_clear_mode(mut self, clear_mode: CameraClearMode) -> Self {
        self.clear_mode = clear_mode;
        self
    }

    /// The 2D or 3D renderer asset the camera draws with, or `None` when none is resolved.
    pub fn renderer(&self) -> Option<AssetRef<AcaciaRenderer>> {
        self.renderer
    }

    pub fn with_renderer(mut self, renderer: Option<AssetRef<AcaciaRenderer>>) -> Self {
        self.renderer = renderer;
        self
    }
}

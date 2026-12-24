use crate::{CameraClearMode, CameraSourceKind, CameraViewport, CurrentRenderView};
use acacia_app::RenderLayerMask;
use acacia_core::{AssetId, Entity};

/// One output a frame renders: a camera's view into the frame target or a
/// render texture, or the frame's default output, which has no camera.
///
/// Built with [`RenderOutputDescriptor::new`] and the `with_*` methods; any
/// value not set keeps the default output's.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RenderOutputDescriptor {
    pub(crate) camera_entity: Option<Entity>,
    pub(crate) is_main_camera: bool,
    pub(crate) viewport: CameraViewport,
    pub(crate) clear_mode: CameraClearMode,
    pub(crate) color_clear: Option<acacia_rhi::Color>,
    pub(crate) clear_depth: bool,
    pub(crate) draws_sky: bool,
    pub(crate) environment_effects: crate::camera::EnvironmentEffects,
    pub(crate) pre_exposure: f32,
    pub(crate) target_texture: Option<u64>,
    pub(crate) view: Option<CurrentRenderView>,
    pub(crate) renderer: Option<AssetId>,
    pub(crate) kind: Option<CameraSourceKind>,
    pub(crate) culling_mask: RenderLayerMask,
    pub(crate) zone_query: Option<acacia_zone::ZoneQuery>,
    pub(crate) zone_anchor: Option<Entity>,
    pub(crate) capture: bool,
    pub(crate) clears_target: bool,
    pub(crate) viewport_pixels: Option<crate::camera::CameraViewportPixels>,
    pub(crate) render_extent: Option<(u32, u32)>,
}

impl RenderOutputDescriptor {
    /// The output of `camera_entity` seen from `view`, with the default
    /// output's other values: the main camera's, over the whole frame target,
    /// cleared to black, drawn with the live renderer and seeing every layer.
    pub fn new(camera_entity: Option<Entity>, view: Option<CurrentRenderView>) -> Self {
        Self {
            camera_entity,
            is_main_camera: true,
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(acacia_rhi::Color::BLACK),
            clear_depth: true,
            draws_sky: false,
            environment_effects: crate::camera::EnvironmentEffects::ALL,
            pre_exposure: 1.0,
            target_texture: None,
            view,
            renderer: None,
            kind: None,
            culling_mask: RenderLayerMask::ALL,
            zone_query: None,
            zone_anchor: None,
            capture: false,
            clears_target: false,
            viewport_pixels: None,
            render_extent: None,
        }
    }

    /// The camera the output renders, `None` for the default output.
    pub fn camera_entity(&self) -> Option<Entity> {
        self.camera_entity
    }

    /// Whether the output is the main camera's.
    pub fn is_main_camera(&self) -> bool {
        self.is_main_camera
    }

    /// The part of the target the output covers.
    pub fn viewport(&self) -> CameraViewport {
        self.viewport
    }

    /// How the camera clears its view.
    pub fn clear_mode(&self) -> CameraClearMode {
        self.clear_mode
    }

    /// The colour the output clears to, `None` to keep the target's.
    pub fn color_clear(&self) -> Option<acacia_rhi::Color> {
        self.color_clear
    }

    /// Whether the output clears depth.
    pub fn clear_depth(&self) -> bool {
        self.clear_depth
    }

    /// Whether the output draws the sky behind its scene.
    pub fn draws_sky(&self) -> bool {
        self.draws_sky
    }

    /// The environment effects the camera draws.
    pub fn environment_effects(&self) -> crate::camera::EnvironmentEffects {
        self.environment_effects
    }

    /// The exposure the camera multiplies scene-referred light by.
    pub fn pre_exposure(&self) -> f32 {
        self.pre_exposure
    }

    /// The render texture the output draws into, `None` for the frame target.
    pub fn target_texture(&self) -> Option<u64> {
        self.target_texture
    }

    /// The view the output is seen from.
    pub fn view(&self) -> Option<CurrentRenderView> {
        self.view
    }

    /// The renderer the camera names.
    pub fn renderer(&self) -> Option<AssetId> {
        self.renderer
    }

    /// The kind of camera the output renders.
    pub fn kind(&self) -> Option<CameraSourceKind> {
        self.kind
    }

    /// The layers the camera sees.
    pub fn culling_mask(&self) -> RenderLayerMask {
        self.culling_mask
    }

    /// The zones the output resolves its zone overrides from.
    pub fn zone_query(&self) -> Option<&acacia_zone::ZoneQuery> {
        self.zone_query.as_ref()
    }

    /// The entity the zone query was taken at, when not the camera.
    pub fn zone_anchor(&self) -> Option<Entity> {
        self.zone_anchor
    }

    /// Whether the output is a capture.
    pub fn capture(&self) -> bool {
        self.capture
    }

    /// Whether `color_clear` clears the entire target even when `viewport` covers a sub-rect.
    pub fn clears_target(&self) -> bool {
        self.clears_target
    }

    /// Exact pixel rectangle of the output on its target, overriding normalized float conversion.
    pub fn viewport_pixels(&self) -> Option<crate::camera::CameraViewportPixels> {
        self.viewport_pixels
    }

    /// The explicit pixel extent for intermediate render targets, if set.
    pub fn render_extent(&self) -> Option<(u32, u32)> {
        self.render_extent
    }

    /// Whether the output is the main camera's.
    pub fn with_is_main_camera(mut self, is_main_camera: bool) -> Self {
        self.is_main_camera = is_main_camera;
        self
    }

    /// The part of the target the output covers.
    pub fn with_viewport(mut self, viewport: CameraViewport) -> Self {
        self.viewport = viewport;
        self
    }

    /// How the camera clears its view.
    pub fn with_clear_mode(mut self, clear_mode: CameraClearMode) -> Self {
        self.clear_mode = clear_mode;
        self
    }

    /// The colour the output clears to, `None` to keep the target's.
    pub fn with_color_clear(mut self, color_clear: Option<acacia_rhi::Color>) -> Self {
        self.color_clear = color_clear;
        self
    }

    /// Whether the output clears depth.
    pub fn with_clear_depth(mut self, clear_depth: bool) -> Self {
        self.clear_depth = clear_depth;
        self
    }

    /// Whether the output draws the sky behind its scene.
    pub fn with_draws_sky(mut self, draws_sky: bool) -> Self {
        self.draws_sky = draws_sky;
        self
    }

    /// The environment effects the camera draws.
    pub fn with_environment_effects(mut self, environment_effects: crate::camera::EnvironmentEffects) -> Self {
        self.environment_effects = environment_effects;
        self
    }

    /// The exposure the camera multiplies scene-referred light by before it
    /// is written to `hdr`. Cameras without photometric exposure use `1.0`.
    pub fn with_pre_exposure(mut self, pre_exposure: f32) -> Self {
        self.pre_exposure = pre_exposure;
        self
    }

    /// The render texture the output draws into, `None` for the frame target.
    pub fn with_target_texture(mut self, target_texture: Option<u64>) -> Self {
        self.target_texture = target_texture;
        self
    }

    /// The renderer the camera names. `None`, or a renderer with no pipeline in
    /// [`crate::CameraRenderers`], draws with the pipeline of the camera's `kind`
    /// there, else with the live [`crate::AcaciaRenderer`].
    pub fn with_renderer(mut self, renderer: Option<AssetId>) -> Self {
        self.renderer = renderer;
        self
    }

    /// The kind of camera the output renders, `None` for an output with no
    /// camera.
    pub fn with_kind(mut self, kind: Option<CameraSourceKind>) -> Self {
        self.kind = kind;
        self
    }

    /// The layers the camera sees.
    pub fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = culling_mask;
        self
    }

    /// The zones the output resolves its zone overrides from.
    pub fn with_zone_query(mut self, zone_query: Option<acacia_zone::ZoneQuery>) -> Self {
        self.zone_query = zone_query;
        self
    }

    /// The entity the zone query was taken at, when not the camera.
    pub fn with_zone_anchor(mut self, zone_anchor: Option<Entity>) -> Self {
        self.zone_anchor = zone_anchor;
        self
    }

    /// Whether the output is a capture: a still of its whole target, at full
    /// scale, that no later frame resolves.
    pub fn with_capture(mut self, capture: bool) -> Self {
        self.capture = capture;
        self
    }

    /// Whether `color_clear` clears the entire output target even when
    /// `viewport` covers only part of it, such as a letterboxed frame.
    pub fn with_clears_target(mut self, clears_target: bool) -> Self {
        self.clears_target = clears_target;
        self
    }

    /// Exact pixel rectangle of the output on its target, avoiding float
    /// rounding when integer letterboxing places the output at exact pixels.
    pub fn with_viewport_pixels(mut self, viewport_pixels: Option<crate::camera::CameraViewportPixels>) -> Self {
        self.viewport_pixels = viewport_pixels;
        self
    }

    /// An explicit pixel extent for intermediate render targets, overriding
    /// `render_scale` for non-capture outputs.
    pub fn with_render_extent(mut self, render_extent: Option<(u32, u32)>) -> Self {
        self.render_extent = render_extent;
        self
    }
}

impl Default for RenderOutputDescriptor {
    /// The frame's default output, which has no camera.
    fn default() -> Self {
        Self::new(None, None)
    }
}

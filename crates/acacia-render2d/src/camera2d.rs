//! Native 2D camera component and projection helpers.
//!
//! `Camera2D` is a camera of its own; it does not require or mirror a
//! `Camera3D` component.

use acacia_core::engine::{ToGlam, script_size, unsigned_size};
pub(crate) mod pixel_perfect;

use acacia_app::RenderLayerMask;
use acacia_core::{AssetRef, Color, Entity, Rect, TextureRef, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Component, World};
use acacia_gpu::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
pub use acacia_render::ScreenSize;
use acacia_render::TargetTextureError;
use acacia_render::camera::{AcaciaRenderer2D, AcaciaRenderer2DId, CameraClearMode};
use acacia_render::render_texture_asset::{
    AssetTargets, CameraTargetTexture, check_camera_target_texture, resolve_camera_target_from,
};
use acacia_rhi::Handle;
use acacia_zone::ZoneLayerMask;
use glam::Vec2;

pub(crate) use pixel_perfect::{
    Camera2DProjection, DEFAULT_REFERENCE_HEIGHT, DEFAULT_REFERENCE_WIDTH, UNSET_RAW, default_reference_resolution,
    default_unset_raw, framing_mode_from_raw, framing_mode_to_raw, pixel_snap_mode_from_raw, pixel_snap_mode_to_raw,
    resolve_camera_2d_projection, scaling_mode_from_raw, scaling_mode_to_raw, to_output_upscale_filter,
    upscale_filter_from_raw, upscale_filter_to_raw,
};
pub use pixel_perfect::{
    PixelFramingMode, PixelPerfectDefaults, PixelScalingMode, PixelSnapMode, PixelUpscaleFilter, Render2DSettings,
};

use crate::camera_selection::active_camera_2d;
use crate::pipeline::SpriteTargetSpace;
pub use crate::units::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};

/// Default ortho near plane (matches pinned 2D convention).
pub const DEFAULT_NEAR: f32 = -acacia_core::engine::VIEW_2D_DEPTH;
/// Default ortho far plane (matches pinned 2D convention).
pub const DEFAULT_FAR: f32 = acacia_core::engine::VIEW_2D_DEPTH;
/// Default zoom (matches pinned 2D convention).
pub const DEFAULT_ZOOM: f32 = 1.0;

/// Why a [`Camera2D`] refused a value or a script call.
#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Camera2DError {
    #[error("entity is not alive")]
    EntityDead,
    #[error("entity has no Camera2D component")]
    MissingCamera,
    #[error("camera coordinate or world size input must be finite")]
    NonFiniteInput,
    #[error("Camera2D fitting requires positive finite world extents, pixel density and screen size")]
    InvalidViewportFit,
    #[error("Camera2D zoom must be finite and greater than zero")]
    ZoomOutOfRange,
    #[error("Camera2D viewport must be a non-empty rectangle inside the render target")]
    ViewportOutOfRange,
    #[error("Camera2D reference_resolution width and height must be greater than zero")]
    ReferenceResolutionOutOfRange,
}

/// 2D camera marker + zoom + clear color.
///
/// Defaults:
/// - `zoom = 1.0`
/// - `clear_color = Color::BLACK`
/// - `priority = 0` (active camera selected by highest priority; ties broken
///   by entity index)
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.Camera2D",
    icon = acacia_node::EditorIcons::CAMERA,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct Camera2D {
    #[node_component(rename = "Zoom", default = DEFAULT_ZOOM)]
    pub(crate) zoom: f32,
    #[node_component(rename = "ClearColor", group = acacia_render::camera::ClearColorKeys)]
    pub(crate) clear_color: Color,
    #[node_component(rename = "Viewport", group = crate::camera2d_serde::ViewportRectKeys)]
    pub(crate) viewport: [f32; 4],
    #[serde(skip)]
    #[node_component(rename = "TargetTexture", group = acacia_render::render_texture_asset::RenderTextureAssetField)]
    pub(crate) target_texture: TextureRef,
    #[node_component(rename = "CullingMask", default = u32::MAX, attribute = "RenderLayers")]
    pub(crate) culling_mask: u32,
    #[node_component(rename = "ZoneLayers", default = u32::MAX, attribute = "ZoneLayers")]
    pub(crate) zone_layers: u32,
    #[node_component(rename = "Priority")]
    pub(crate) priority: i32,
    #[node_component(rename = "ClearMode", group = crate::camera2d_serde::ClearModeKey)]
    pub(crate) clear_mode: u8,
    #[node_component(rename = "Renderer")]
    pub(crate) renderer: AcaciaRenderer2DId,
    #[serde(default)]
    #[node_component(rename = "ZoneAnchor", group = acacia_node::node_component::OptionalEntityRefField)]
    #[entities]
    pub(crate) zone_anchor: Option<Entity>,
    #[serde(default)]
    #[node_component(rename = "ScalingMode", group = crate::camera2d_serde::ScalingModeKey)]
    pub(crate) scaling_mode: u8,
    #[serde(default = "default_reference_resolution")]
    #[node_component(rename = "ReferenceResolution", group = crate::camera2d_serde::ReferenceResolutionKeys)]
    pub(crate) reference_resolution: [u32; 2],
    #[serde(default)]
    #[node_component(rename = "FramingMode", group = crate::camera2d_serde::FramingModeKey)]
    pub(crate) framing_mode: u8,
    #[serde(default = "default_unset_raw")]
    #[node_component(rename = "PixelSnapMode", group = crate::camera2d_serde::PixelSnapModeKey)]
    pub(crate) pixel_snap_mode: u8,
    #[serde(default = "default_unset_raw")]
    #[node_component(rename = "UpscaleFilter", group = crate::camera2d_serde::UpscaleFilterKey)]
    pub(crate) upscale_filter: u8,
    #[serde(default)]
    #[node_component(rename = "SmoothCamera", default = false)]
    pub(crate) smooth_camera: bool,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            clear_color: Color::BLACK,
            viewport: [0.0, 0.0, 1.0, 1.0],
            target_texture: TextureRef::nil(),
            culling_mask: u32::MAX,
            zone_layers: u32::MAX,
            priority: 0,
            clear_mode: clear_mode_to_raw(CameraClearMode::SolidColor),
            renderer: AcaciaRenderer2DId::default(),
            zone_anchor: None,
            scaling_mode: scaling_mode_to_raw(PixelScalingMode::Free),
            reference_resolution: default_reference_resolution(),
            framing_mode: framing_mode_to_raw(PixelFramingMode::Letterbox),
            pixel_snap_mode: UNSET_RAW,
            upscale_filter: UNSET_RAW,
            smooth_camera: false,
        }
    }
}

impl Camera2D {
    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    /// How much the view magnifies the world: finite and above zero.
    pub fn set_zoom(&mut self, zoom: f32) -> Result<(), Camera2DError> {
        if !zoom.is_finite() || zoom <= 0.0 {
            return Err(Camera2DError::ZoomOutOfRange);
        }
        self.zoom = zoom;
        Ok(())
    }

    /// [`Self::set_zoom`] on a camera being built.
    pub fn with_zoom(mut self, zoom: f32) -> Result<Self, Camera2DError> {
        self.set_zoom(zoom)?;
        Ok(self)
    }

    /// The color a solid clear fills the view with.
    pub const fn clear_color(&self) -> Color {
        self.clear_color
    }

    pub fn set_clear_color(&mut self, clear_color: Color) {
        self.clear_color = clear_color;
    }

    #[must_use]
    pub const fn with_clear_color(mut self, clear_color: Color) -> Self {
        self.clear_color = clear_color;
        self
    }

    pub fn viewport(&self) -> acacia_render::CameraViewport {
        acacia_render::CameraViewport {
            x: self.viewport[0],
            y: self.viewport[1],
            width: self.viewport[2],
            height: self.viewport[3],
        }
    }

    /// The part of the render target to draw into. An empty rectangle or one
    /// that leaves the target is refused.
    pub fn set_viewport(&mut self, viewport: acacia_render::CameraViewport) -> Result<(), Camera2DError> {
        if !acacia_render::engine::camera_viewport_is_inside_target(viewport) {
            return Err(Camera2DError::ViewportOutOfRange);
        }
        self.viewport = [viewport.x, viewport.y, viewport.width, viewport.height];
        Ok(())
    }

    /// [`Self::set_viewport`] on a camera being built.
    pub fn with_viewport(mut self, viewport: acacia_render::CameraViewport) -> Result<Self, Camera2DError> {
        self.set_viewport(viewport)?;
        Ok(self)
    }

    pub const fn target_texture(&self) -> TextureRef {
        self.target_texture
    }

    pub fn set_target_texture(&mut self, target_texture: TextureRef) -> Result<(), TargetTextureError> {
        let target_texture = check_camera_target_texture(target_texture)?;
        self.target_texture = target_texture;
        Ok(())
    }

    pub fn with_target_texture(mut self, target_texture: TextureRef) -> Result<Self, TargetTextureError> {
        self.set_target_texture(target_texture)?;
        Ok(self)
    }

    pub const fn culling_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.culling_mask)
    }

    pub fn set_culling_mask(&mut self, culling_mask: RenderLayerMask) {
        self.culling_mask = culling_mask.value();
    }

    #[must_use]
    pub const fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = culling_mask.value();
        self
    }

    pub const fn zone_layers(&self) -> ZoneLayerMask {
        ZoneLayerMask::new(self.zone_layers)
    }

    pub fn set_zone_layers(&mut self, zone_layers: ZoneLayerMask) {
        self.zone_layers = zone_layers.value();
    }

    #[must_use]
    pub const fn with_zone_layers(mut self, zone_layers: ZoneLayerMask) -> Self {
        self.zone_layers = zone_layers.value();
        self
    }

    pub const fn priority(&self) -> i32 {
        self.priority
    }

    pub fn set_priority(&mut self, priority: i32) {
        self.priority = priority;
    }

    #[must_use]
    pub const fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub const fn zone_anchor(&self) -> Option<Entity> {
        self.zone_anchor
    }

    pub fn set_zone_anchor(&mut self, zone_anchor: Option<Entity>) {
        self.zone_anchor = zone_anchor;
    }

    #[must_use]
    pub const fn with_zone_anchor(mut self, zone_anchor: Option<Entity>) -> Self {
        self.zone_anchor = zone_anchor;
        self
    }

    /// The 2D renderer asset this camera draws with, or a nil reference for the
    /// project's default 2D renderer. If the asset is unknown, belongs to
    /// another camera kind, or is absent in the active quality level, an
    /// error is reported in the log and the default 2D renderer is used.
    pub fn renderer(&self) -> AssetRef<AcaciaRenderer2D> {
        AssetRef::new(self.renderer.0)
    }

    /// Set the 2D renderer asset this camera draws with, or a nil reference for the
    /// project's default 2D renderer. A bad or wrong-kind renderer is
    /// reported in the log and the default 2D renderer is used.
    pub fn set_renderer(&mut self, renderer: AssetRef<AcaciaRenderer2D>) {
        self.renderer = AcaciaRenderer2DId(renderer.id());
    }

    /// Builder setting [`Self::renderer`].
    #[must_use]
    pub fn with_renderer(mut self, renderer: AssetRef<AcaciaRenderer2D>) -> Self {
        self.set_renderer(renderer);
        self
    }

    /// Zoom that fits the complete requested world extent in this viewport.
    /// Call again after the viewport, window size or pixel density changes.
    pub(crate) fn fit_zoom(
        &self,
        world_size: Vector2,
        screen: &ScreenSize,
        settings: &Render2DSettings,
    ) -> Option<f32> {
        if !world_size.is_finite()
            || world_size.to_glam().min_element() <= 0.0
            || screen.width() == 0
            || screen.height() == 0
        {
            return None;
        }
        let proj = resolve_camera_2d_projection(self, Vec2::ZERO, screen, settings);
        let (unit_half_w, unit_half_h) = proj.unit_half_extents;
        let zoom = ((2.0 * unit_half_w) / world_size.x).min((2.0 * unit_half_h) / world_size.y);
        (zoom.is_finite() && zoom > 0.0).then_some(zoom)
    }

    pub fn clear_mode(&self) -> CameraClearMode {
        clear_mode_from_raw(self.clear_mode)
    }

    pub fn set_clear_mode(&mut self, mode: CameraClearMode) {
        self.clear_mode = clear_mode_to_raw(mode);
    }

    #[must_use]
    pub fn with_clear_mode(mut self, mode: CameraClearMode) -> Self {
        self.set_clear_mode(mode);
        self
    }

    pub const fn scaling_mode(&self) -> PixelScalingMode {
        scaling_mode_from_raw(self.scaling_mode)
    }

    pub fn set_scaling_mode(&mut self, mode: PixelScalingMode) {
        self.scaling_mode = scaling_mode_to_raw(mode);
    }

    #[must_use]
    pub const fn with_scaling_mode(mut self, mode: PixelScalingMode) -> Self {
        self.scaling_mode = scaling_mode_to_raw(mode);
        self
    }

    pub const fn reference_resolution(&self) -> Vector2Int {
        script_size(self.reference_resolution)
    }

    /// The pixel size the view is drawn at before scaling, both sides above
    /// zero.
    pub fn set_reference_resolution(&mut self, resolution: Vector2Int) -> Result<(), Camera2DError> {
        if resolution.x <= 0 || resolution.y <= 0 {
            return Err(Camera2DError::ReferenceResolutionOutOfRange);
        }
        self.reference_resolution = unsigned_size(resolution);
        Ok(())
    }

    /// [`Self::set_reference_resolution`] on a camera being built.
    pub fn with_reference_resolution(mut self, resolution: Vector2Int) -> Result<Self, Camera2DError> {
        self.set_reference_resolution(resolution)?;
        Ok(self)
    }

    pub const fn framing_mode(&self) -> PixelFramingMode {
        framing_mode_from_raw(self.framing_mode)
    }

    pub fn set_framing_mode(&mut self, mode: PixelFramingMode) {
        self.framing_mode = framing_mode_to_raw(mode);
    }

    #[must_use]
    pub const fn with_framing_mode(mut self, mode: PixelFramingMode) -> Self {
        self.framing_mode = framing_mode_to_raw(mode);
        self
    }

    /// Per-camera texel-grid snapping override.
    ///
    /// `None` uses the project's 2D renderer setting; `Some(PixelSnapMode::None)`
    /// turns snapping off for this camera.
    pub const fn pixel_snap_mode(&self) -> Option<PixelSnapMode> {
        pixel_snap_mode_from_raw(self.pixel_snap_mode)
    }

    /// Set the per-camera texel-grid snapping override.
    ///
    /// Pass `None` to inherit the project's 2D renderer setting, or
    /// `Some(PixelSnapMode::None)` to turn snapping off for this camera.
    pub fn set_pixel_snap_mode(&mut self, mode: Option<PixelSnapMode>) {
        self.pixel_snap_mode = pixel_snap_mode_to_raw(mode);
    }

    /// Builder setting [`Self::pixel_snap_mode`]: `None` inherits the project's
    /// 2D renderer setting, while `Some(PixelSnapMode::None)` turns snapping off
    /// for this camera.
    #[must_use]
    pub const fn with_pixel_snap_mode(mut self, mode: Option<PixelSnapMode>) -> Self {
        self.pixel_snap_mode = pixel_snap_mode_to_raw(mode);
        self
    }

    /// Per-camera virtual-target upscale filter override.
    ///
    /// `None` uses the project's 2D renderer setting; `Some(PixelUpscaleFilter::Nearest)`
    /// forces nearest-neighbour upscaling for this camera.
    pub const fn upscale_filter(&self) -> Option<PixelUpscaleFilter> {
        upscale_filter_from_raw(self.upscale_filter)
    }

    /// Set the per-camera virtual-target upscale filter override.
    ///
    /// Pass `None` to inherit the project's 2D renderer setting, or an explicit
    /// filter such as `Some(PixelUpscaleFilter::Nearest)` to override it for this
    /// camera.
    pub fn set_upscale_filter(&mut self, filter: Option<PixelUpscaleFilter>) {
        self.upscale_filter = upscale_filter_to_raw(filter);
    }

    /// Builder setting [`Self::upscale_filter`]: `None` inherits the project's
    /// 2D renderer setting, while `Some(filter)` overrides it for this camera.
    #[must_use]
    pub const fn with_upscale_filter(mut self, filter: Option<PixelUpscaleFilter>) -> Self {
        self.upscale_filter = upscale_filter_to_raw(filter);
        self
    }

    pub const fn smooth_camera(&self) -> bool {
        self.smooth_camera
    }

    pub fn set_smooth_camera(&mut self, smooth_camera: bool) {
        self.smooth_camera = smooth_camera;
    }

    #[must_use]
    pub const fn with_smooth_camera(mut self, smooth_camera: bool) -> Self {
        self.smooth_camera = smooth_camera;
        self
    }
}

impl acacia_render::render_texture_asset::RenderTextureCamera for Camera2D {
    fn target_texture(&self) -> TextureRef {
        self.target_texture
    }
}

/// The clear mode a raw [`Camera2D::clear_mode`] byte names. The component
/// stores the mode as the byte scripts write rather than as
/// [`CameraClearMode`], so a byte outside the enum's range is representable
/// and reads as `SolidColor` — the byte `Default` uses.
pub(crate) fn clear_mode_from_raw(raw: u8) -> CameraClearMode {
    match raw {
        0 => CameraClearMode::Sky,
        1 => CameraClearMode::SolidColor,
        2 => CameraClearMode::DepthOnly,
        3 => CameraClearMode::DontClear,
        _ => CameraClearMode::SolidColor,
    }
}

/// The byte that names a clear mode in [`Camera2D::clear_mode`]: the mode's
/// own number, which [`clear_mode_from_raw`] reads back.
pub(crate) const fn clear_mode_to_raw(mode: CameraClearMode) -> u8 {
    mode as u8
}

/// The size of the target `camera` renders into: its target texture's, or the
/// screen's when it has none.
pub fn camera_2d_target_size(world: &World, camera: &Camera2D) -> ScreenSize {
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let assets = world.get_resource::<AssetTargets>();
    let targets = world.get_resource::<RuntimeRenderTextureRegistry>();
    target_size(camera, screen, assets.as_deref(), targets.as_deref())
}

pub(crate) fn target_size(
    camera: &Camera2D,
    screen: ScreenSize,
    assets: Option<&AssetTargets>,
    targets: Option<&RuntimeRenderTextureRegistry>,
) -> ScreenSize {
    let CameraTargetTexture::RuntimeRenderTexture(bits) =
        resolve_camera_target_from(camera.target_texture, assets, targets)
    else {
        return screen;
    };
    let handle: Handle<RuntimeRenderTextureEntry> = Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER);
    targets
        .and_then(|targets| targets.get(handle))
        .map_or(screen, |target| ScreenSize::new(target.width, target.height))
}

/// Compute the camera's viewport rect in world space.
///
/// Formula:
/// `[p.x - w/(2z), p.x + w/(2z)] x [p.y - h/(2z), p.y + h/(2z)]`
/// where `p` is the camera world position (snapped when the effective
/// [`PixelSnapMode`] is enabled), `z` is the effective zoom, and `w/h` are the
/// active dimensions in world units.
pub fn viewport_rect(cam2d: &Camera2D, cam_position: Vec2, screen: &ScreenSize, settings: &Render2DSettings) -> Rect {
    let proj = resolve_camera_2d_projection(cam2d, cam_position, screen, settings);
    let (half_w, half_h) = proj.visible_half_extents;
    let min = proj.visible_center - Vec2::new(half_w, half_h);
    acacia_core::engine::rect(min.x, min.y, 2.0 * half_w, 2.0 * half_h)
}

/// World-space rectangle covered by the camera's render target, including the
/// 1-texel overscan margin when `smooth_camera` is enabled in `PixelPerfectViewport`
/// on non-capture outputs.
pub(crate) fn render_viewport_rect_for_output(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
    capture: bool,
) -> Rect {
    let proj = crate::camera2d::pixel_perfect::resolve_camera_2d_projection_for_output(
        cam2d,
        cam_position,
        screen,
        settings,
        capture,
    );
    let (half_w, half_h) = proj.half_extents;
    let min = proj.center - Vec2::new(half_w, half_h);
    acacia_core::engine::rect(min.x, min.y, 2.0 * half_w, 2.0 * half_h)
}

/// Convert a screen-space point (pixels, origin top-left, +Y down) into a
/// world-space point (origin at camera position, +Y up).
pub fn screen_to_world(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen_point: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> Vec2 {
    let proj = resolve_camera_2d_projection(cam2d, cam_position, screen, settings);
    let (half_w, half_h) = proj.visible_half_extents;
    let viewport = proj.active_pixels;
    let w = viewport.width as f32;
    let h = viewport.height as f32;
    // Map [0, w] x [0, h] to [-half_w, half_w] x [half_h, -half_h] (+Y up).
    let nx = (screen_point.x - viewport.x as f32) / w * 2.0 - 1.0;
    let ny = 1.0 - (screen_point.y - viewport.y as f32) / h * 2.0;
    Vec2::new(proj.visible_center.x + nx * half_w, proj.visible_center.y + ny * half_h)
}

/// Convert a world-space point into screen-space pixels (origin top-left, +Y
/// down).
pub fn world_to_screen(
    cam2d: &Camera2D,
    cam_position: Vec2,
    world_point: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> Vec2 {
    let proj = resolve_camera_2d_projection(cam2d, cam_position, screen, settings);
    let (half_w, half_h) = proj.visible_half_extents;
    let viewport = proj.active_pixels;
    let w = viewport.width as f32;
    let h = viewport.height as f32;
    let rel = world_point - proj.visible_center;
    let nx = rel.x / half_w;
    let ny = rel.y / half_h;
    Vec2::new(
        viewport.x as f32 + (nx + 1.0) * 0.5 * w,
        viewport.y as f32 + (1.0 - ny) * 0.5 * h,
    )
}

/// Compute viewport rect using an entity's `WorldTransform2D` as the camera
/// position. Convenience helper for systems that already have the global
/// transform handy.
pub fn viewport_rect_from_transform(
    cam2d: &Camera2D,
    transform: &WorldTransform2D,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> Rect {
    viewport_rect(cam2d, transform.position().to_glam(), screen, settings)
}

/// Return the active `Camera2D`'s `clear_color`, picking the entity with
/// the highest `priority`, then the lower entity index. Returns `None` when no
/// `Camera2D` exists in the world.
///
/// Used by 2D render features writing directly to the swapchain to drive the
/// graph clear color from the active 2D camera. The shared render driver starts
/// with a black target; the 2D feature overrides that clear from Camera2D.
pub fn active_camera_2d_background(world: &acacia_ecs::world::World) -> Option<Color> {
    active_camera_2d(world).map(|(_, camera)| camera.clear_color)
}

/// Build a wgpu clear color matching the active `Camera2D.clear_color`,
/// converted from sRGB to linear so the swapchain (`Bgra8UnormSrgb`) stores
/// the exact authored values. Alpha is passed through unchanged.
///
/// Returns `None` when no `Camera2D` exists — callers should leave the graph's
/// `color_clear` untouched in that case so the surrounding pipeline keeps its
/// default.
pub fn active_camera_2d_clear_color(world: &acacia_ecs::world::World) -> Option<acacia_rhi::Color> {
    let linear = active_camera_2d_background(world)?.to_linear();
    Some(acacia_rhi::Color {
        r: linear.x as f64,
        g: linear.y as f64,
        b: linear.z as f64,
        a: linear.w as f64,
    })
}

/// The clear colour that stores `background` in a `format` attachment holding
/// `space`'s light, as the sprites write it there. They write sRGB-encoded
/// display colours to a non-sRGB target, so the authored colour clears such a
/// target as it is, and is linearized for an sRGB target, which encodes it on
/// store. A 3D camera's `hdr` and a linear target hold the colour as linear
/// light, as authored. Alpha is passed through unchanged.
pub(crate) fn camera2d_clear_color(
    background: Color,
    format: acacia_rhi::TextureFormat,
    space: SpriteTargetSpace,
) -> acacia_rhi::Color {
    let linearize = match space {
        SpriteTargetSpace::SceneReferred | SpriteTargetSpace::Linear => true,
        SpriteTargetSpace::Display => format.is_srgb(),
    };
    if linearize {
        let linear = background.to_linear();
        acacia_rhi::Color {
            r: linear.x as f64,
            g: linear.y as f64,
            b: linear.z as f64,
            a: linear.w as f64,
        }
    } else {
        acacia_rhi::Color {
            r: background.r() as f64,
            g: background.g() as f64,
            b: background.b() as f64,
            a: background.a() as f64,
        }
    }
}

#[cfg(test)]
#[path = "tests/camera2d/mod.rs"]
mod tests;

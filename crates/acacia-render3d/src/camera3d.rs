use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;

use acacia_app::{RenderLayerMask, Time};
use acacia_core::{AssetRef, Color, Entity, Frustum, Matrix4x4, Ray, TextureRef, Vector2, Vector3};
use acacia_ecs::{Active, Component, Resource, World, WorldTransform3D};
use acacia_render::TargetTextureError;
use acacia_render::render_texture_asset::{check_camera_target_texture, resolve_camera_target};
use acacia_zone::ZoneLayerMask;
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;
use glam::{Vec2, Vec3, Vec4};

#[cfg(feature = "native-scripts")]
mod script_world;

/// Failure returned by [`Camera3D`] projection and script world operations.
#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Camera3DError {
    #[error("camera viewport width and height must be finite and positive")]
    InvalidViewport,
    #[error("camera coordinate input must be finite")]
    NonFiniteInput,
    #[error("point is at camera position")]
    PointAtCameraPlane,
    #[error("view-projection matrix is not invertible")]
    SingularViewProjection,
    #[error("degenerate projection")]
    DegenerateProjection,
    #[error("degenerate picking ray")]
    DegenerateRay,
    #[error("picking ray is parallel to the camera plane")]
    RayParallelToCameraPlane,
    #[error("entity is not alive")]
    EntityDead,
    #[error("entity has no Camera3D component")]
    MissingCamera,
    #[error("camera stack owner must use CameraRenderType::Base")]
    NotBaseCamera,
    #[error("overlay camera must use CameraRenderType::Overlay")]
    NotOverlayCamera,
    #[error("base camera cannot be added to its own overlay stack")]
    SelfOverlay,
    #[error("camera overlay stack resource is unavailable")]
    MissingOverlayStack,
    #[error("camera lens field of view must be finite and in (0, PI) radians")]
    FieldOfViewOutOfRange,
    #[error("camera lens clip planes must be finite, the near one positive and the far one beyond it")]
    ClipPlanesOutOfRange,
    #[error("camera lens sensor height must be finite and positive")]
    SensorHeightOutOfRange,
    #[error("camera lens aperture must be finite and positive")]
    ApertureOutOfRange,
    #[error("camera lens focus distance must be finite and positive")]
    FocusDistanceOutOfRange,
    #[error("camera lens blade count must be at least 3")]
    BladeCountOutOfRange,
    #[error("camera lens blade rotation must be finite")]
    BladeRotationOutOfRange,
    #[error("camera lens blade curvature must be in 0..=1")]
    BladeCurvatureOutOfRange,
    #[error("camera focal length must be finite, positive and long enough to leave a field of view below PI")]
    FocalLengthOutOfRange,
    #[error("camera aspect must be finite and positive")]
    AspectOutOfRange,
    #[error("camera orthographic size must be finite and positive")]
    OrthographicSizeOutOfRange,
    #[error("camera shutter time must be finite and positive")]
    ShutterTimeOutOfRange,
    #[error("camera ISO must be finite and positive")]
    IsoOutOfRange,
    #[error("camera exposure values and EV100 bounds must be finite")]
    ExposureValueOutOfRange,
    #[error("camera exposure speeds must be finite and not negative")]
    ExposureSpeedOutOfRange,
    #[error("camera exposure percentages must be in 0..=100")]
    ExposurePercentOutOfRange,
    #[error("camera viewport must be a non-empty rectangle inside the render target")]
    ViewportOutOfRange,
}

use crate::camera_lens::CameraLens;
use crate::camera_selection3d::ExclusiveCamera3D;
use crate::exposure::ExposureSettings;

use acacia_render::camera::{
    AcaciaRenderer3D, AcaciaRenderer3DId, CameraClearMode, CameraRenderType, CameraViewport, CurrentRenderView,
    RenderViewSpace,
};

/// How a camera projects the scene. The field of view and clip planes it
/// projects with are the camera's [`CameraLens`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum ProjectionType {
    /// Things get smaller with distance, by the lens's field of view.
    #[default]
    Perspective,
    /// Things keep their size, by the camera's orthographic size.
    Orthographic,
}

/// How a [`Camera3D`] frames the scene. The aspect and the orthographic size
/// stay whatever the projection type, so a camera can switch between the two.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Projection {
    pub(crate) projection_type: ProjectionType,
    /// Width over height.
    pub(crate) aspect: f32,
    /// The view volume's full height, in metres.
    pub(crate) orthographic_size: f32,
}

impl Projection {
    pub(crate) const DEFAULT_ASPECT: f32 = 16.0 / 9.0;
    pub(crate) const DEFAULT_ORTHOGRAPHIC_SIZE: f32 = 20.0;
}

impl Default for Projection {
    fn default() -> Self {
        Self {
            projection_type: ProjectionType::Perspective,
            aspect: Self::DEFAULT_ASPECT,
            orthographic_size: Self::DEFAULT_ORTHOGRAPHIC_SIZE,
        }
    }
}

/// A cinema camera's default shutter: half the frame time of 24 fps footage,
/// the 180-degree rule.
const DEFAULT_SHUTTER_TIME: f32 = 1.0 / 50.0;

/// The sensitivity EV100 is defined at, so a Physical camera at its defaults
/// reads its aperture and shutter without an ISO offset.
const DEFAULT_ISO: f32 = 100.0;

fn default_shutter_time() -> f32 {
    DEFAULT_SHUTTER_TIME
}

fn default_iso() -> f32 {
    DEFAULT_ISO
}

/// The field order is the descriptor's field order, which is the order the
/// inspector lays a camera out: framing, the lens and shutter, exposure,
/// then whether it draws and when, then what it clears to, then where it draws
/// and what it sees, then the renderer it draws with.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render3d.Camera3D",
    icon = acacia_node::EditorIcons::CAMERA,
    name = "Camera3D",
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Camera3D {
    #[node_component(rename = "Projection", group = Projection)]
    pub(crate) projection: Projection,
    #[serde(default)]
    #[node_component(rename = "Lens", group = CameraLens)]
    pub(crate) lens: CameraLens,
    /// How long the shutter stays open, in seconds. It drives exposure only,
    /// in Physical mode, and never stays open longer than a frame.
    #[serde(default = "default_shutter_time")]
    #[node_component(rename = "ShutterTime", default = DEFAULT_SHUTTER_TIME)]
    pub(crate) shutter_time: f32,
    /// Sensor sensitivity, which Physical exposure reads.
    #[serde(default = "default_iso")]
    #[node_component(rename = "Iso", display = "ISO", default = DEFAULT_ISO)]
    pub(crate) iso: f32,
    #[serde(default)]
    #[node_component(rename = "Exposure", group = ExposureSettings)]
    pub(crate) exposure: ExposureSettings,
    #[node_component(rename = "Priority")]
    pub(crate) priority: i32,
    #[node_component(rename = "ClearMode")]
    pub(crate) clear_mode: CameraClearMode,
    #[node_component(rename = "RenderType")]
    pub(crate) render_type: CameraRenderType,
    #[node_component(rename = "ClearColor", group = acacia_render::camera::ClearColorKeys)]
    pub(crate) clear_color: Color,
    #[node_component(rename = "Viewport", group = CameraViewport)]
    pub(crate) viewport: CameraViewport,
    #[node_component(rename = "CullingMask", default = u32::MAX, attribute = "RenderLayers")]
    pub(crate) culling_mask: u32,
    #[node_component(rename = "ZoneLayers", default = u32::MAX, attribute = "ZoneLayers")]
    pub(crate) zone_layers: u32,
    #[serde(skip)]
    #[node_component(rename = "TargetTexture", group = acacia_render::render_texture_asset::RenderTextureAssetField)]
    pub(crate) target_texture: TextureRef,
    #[node_component(rename = "Renderer")]
    pub(crate) renderer: AcaciaRenderer3DId,
    #[serde(default)]
    #[node_component(rename = "EnvironmentEffects", group = acacia_render::EnvironmentEffects)]
    pub(crate) environment_effects: acacia_render::EnvironmentEffects,
    #[serde(default)]
    #[node_component(rename = "ZoneAnchor", group = acacia_node::node_component::OptionalEntityRefField)]
    #[entities]
    pub(crate) zone_anchor: Option<Entity>,
}

pub fn camera_3d_viewports_into(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    let exclusive = ExclusiveCamera3D::of(world);
    world.query_each::<(Entity, &Camera3D), Active, ()>(|(entity, camera)| {
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            && resolve_camera_target(world, camera.target_texture()).is_ready()
        {
            viewports.insert(entity, camera.viewport.sanitized());
        }
    });
}

impl acacia_render::render_texture_asset::RenderTextureCamera for Camera3D {
    fn target_texture(&self) -> TextureRef {
        self.target_texture
    }
}

pub fn is_camera_3d_target(world: &World, target: Entity) -> bool {
    world.get_component::<Camera3D>(target).is_some()
}

#[derive(Debug, Default, Clone)]
pub struct CameraOverlayStack {
    overlays_by_base: HashMap<Entity, Vec<Entity>>,
}

impl Resource for CameraOverlayStack {}

impl CameraOverlayStack {
    pub fn overlays(&self, base: Entity) -> &[Entity] {
        self.overlays_by_base.get(&base).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn set_overlays(&mut self, base: Entity, overlays: Vec<Entity>) {
        let mut unique = Vec::with_capacity(overlays.len());
        for overlay in overlays {
            if overlay != base && !unique.contains(&overlay) {
                unique.push(overlay);
            }
        }

        if unique.is_empty() {
            self.overlays_by_base.remove(&base);
        } else {
            self.overlays_by_base.insert(base, unique);
        }
    }

    pub fn add_overlay(&mut self, base: Entity, overlay: Entity) {
        if overlay == base {
            return;
        }
        let overlays = self.overlays_by_base.entry(base).or_default();
        if !overlays.contains(&overlay) {
            overlays.push(overlay);
        }
    }

    pub fn remove_overlay(&mut self, base: Entity, overlay: Entity) {
        if let Some(overlays) = self.overlays_by_base.get_mut(&base) {
            overlays.retain(|entity| *entity != overlay);
            if overlays.is_empty() {
                self.overlays_by_base.remove(&base);
            }
        }
    }

    pub fn clear(&mut self, base: Entity) {
        self.overlays_by_base.remove(&base);
    }

    pub fn overlay_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.overlays_by_base
            .values()
            .flat_map(|overlays| overlays.iter().copied())
    }
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            projection: Projection::default(),
            lens: CameraLens::default(),
            shutter_time: DEFAULT_SHUTTER_TIME,
            iso: DEFAULT_ISO,
            exposure: ExposureSettings::default(),
            priority: 0,
            clear_mode: CameraClearMode::Sky,
            environment_effects: acacia_render::EnvironmentEffects::ALL,
            render_type: CameraRenderType::Base,
            clear_color: Color::BLACK,
            viewport: CameraViewport::FULL,
            culling_mask: u32::MAX,
            zone_layers: u32::MAX,
            target_texture: TextureRef::nil(),
            renderer: AcaciaRenderer3DId::default(),
            zone_anchor: None,
        }
    }
}

/// `value`, when it is finite and positive, else `error`.
fn positive(value: f32, error: Camera3DError) -> Result<f32, Camera3DError> {
    (value.is_finite() && value > 0.0).then_some(value).ok_or(error)
}

impl Camera3D {
    pub const fn projection_type(&self) -> ProjectionType {
        self.projection.projection_type
    }

    pub fn set_projection_type(&mut self, projection_type: ProjectionType) {
        self.projection.projection_type = projection_type;
    }

    #[must_use]
    pub const fn with_projection_type(mut self, projection_type: ProjectionType) -> Self {
        self.projection.projection_type = projection_type;
        self
    }

    /// Viewport width-to-height aspect ratio.
    pub const fn aspect(&self) -> f32 {
        self.projection.aspect
    }

    /// Set the viewport width-to-height aspect ratio, finite and positive.
    pub fn set_aspect(&mut self, aspect: f32) -> Result<(), Camera3DError> {
        self.projection.aspect = positive(aspect, Camera3DError::AspectOutOfRange)?;
        Ok(())
    }

    /// Builder setting [`Self::aspect`].
    pub fn with_aspect(mut self, aspect: f32) -> Result<Self, Camera3DError> {
        self.set_aspect(aspect)?;
        Ok(self)
    }

    /// Full vertical height of the orthographic view volume in world units. A
    /// perspective camera keeps it unused.
    pub const fn orthographic_size(&self) -> f32 {
        self.projection.orthographic_size
    }

    /// Set the full vertical height of the orthographic view volume, finite
    /// and positive.
    pub fn set_orthographic_size(&mut self, size: f32) -> Result<(), Camera3DError> {
        self.projection.orthographic_size = positive(size, Camera3DError::OrthographicSizeOutOfRange)?;
        Ok(())
    }

    /// Builder setting [`Self::orthographic_size`].
    pub fn with_orthographic_size(mut self, size: f32) -> Result<Self, Camera3DError> {
        self.set_orthographic_size(size)?;
        Ok(self)
    }

    /// The 3D renderer asset this camera draws with, or a nil reference for the
    /// project's default 3D renderer. If the asset is unknown, belongs to
    /// another camera kind, or is absent in the active quality level, an
    /// error is reported in the log and the default 3D renderer is used.
    pub fn renderer(&self) -> AssetRef<AcaciaRenderer3D> {
        AssetRef::new(self.renderer.0)
    }

    /// Set the 3D renderer asset this camera draws with, or a nil reference for the
    /// project's default 3D renderer. A bad or wrong-kind renderer is
    /// reported in the log and the default 3D renderer is used.
    pub fn set_renderer(&mut self, renderer: AssetRef<AcaciaRenderer3D>) {
        self.renderer = AcaciaRenderer3DId(renderer.id());
    }

    /// Builder setting [`Self::renderer`].
    #[must_use]
    pub fn with_renderer(mut self, renderer: AssetRef<AcaciaRenderer3D>) -> Self {
        self.set_renderer(renderer);
        self
    }

    pub const fn lens(&self) -> CameraLens {
        self.lens
    }

    /// Set the lens. Refused when one of its values is out of the range its
    /// field gives.
    pub fn set_lens(&mut self, lens: CameraLens) -> Result<(), Camera3DError> {
        self.lens = lens.checked()?;
        Ok(())
    }

    /// Builder setting [`Self::lens`].
    pub fn with_lens(mut self, lens: CameraLens) -> Result<Self, Camera3DError> {
        self.set_lens(lens)?;
        Ok(self)
    }

    /// How long the shutter stays open, in seconds.
    pub const fn shutter_time(&self) -> f32 {
        self.shutter_time
    }

    /// Set the shutter time in seconds, finite and positive.
    pub fn set_shutter_time(&mut self, shutter_time: f32) -> Result<(), Camera3DError> {
        self.shutter_time = positive(shutter_time, Camera3DError::ShutterTimeOutOfRange)?;
        Ok(())
    }

    /// Builder setting [`Self::shutter_time`].
    pub fn with_shutter_time(mut self, shutter_time: f32) -> Result<Self, Camera3DError> {
        self.set_shutter_time(shutter_time)?;
        Ok(self)
    }

    /// Sensor sensitivity.
    pub const fn iso(&self) -> f32 {
        self.iso
    }

    /// Set the sensor sensitivity, finite and positive.
    pub fn set_iso(&mut self, iso: f32) -> Result<(), Camera3DError> {
        self.iso = positive(iso, Camera3DError::IsoOutOfRange)?;
        Ok(())
    }

    /// Builder setting [`Self::iso`].
    pub fn with_iso(mut self, iso: f32) -> Result<Self, Camera3DError> {
        self.set_iso(iso)?;
        Ok(self)
    }

    /// The exposure this camera authors; [`Self::resolve_exposure`] gives the
    /// one in effect inside its zones.
    pub const fn exposure(&self) -> ExposureSettings {
        self.exposure
    }

    /// Set the exposure: finite values, speeds that are not negative and
    /// percentages in 0..=100.
    pub fn set_exposure(&mut self, exposure: ExposureSettings) -> Result<(), Camera3DError> {
        self.exposure = exposure.checked()?;
        Ok(())
    }

    /// Builder setting [`Self::exposure`].
    pub fn with_exposure(mut self, exposure: ExposureSettings) -> Result<Self, Camera3DError> {
        self.set_exposure(exposure)?;
        Ok(self)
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

    pub const fn clear_mode(&self) -> CameraClearMode {
        self.clear_mode
    }

    pub fn set_clear_mode(&mut self, clear_mode: CameraClearMode) {
        self.clear_mode = clear_mode;
    }

    #[must_use]
    pub const fn with_clear_mode(mut self, clear_mode: CameraClearMode) -> Self {
        self.clear_mode = clear_mode;
        self
    }

    pub const fn render_type(&self) -> CameraRenderType {
        self.render_type
    }

    pub fn set_render_type(&mut self, render_type: CameraRenderType) {
        self.render_type = render_type;
    }

    #[must_use]
    pub const fn with_render_type(mut self, render_type: CameraRenderType) -> Self {
        self.render_type = render_type;
        self
    }

    /// The color a solid clear fills the view with.
    pub const fn clear_color(&self) -> Color {
        self.clear_color
    }

    /// Set the color a solid clear fills the view with.
    pub fn set_clear_color(&mut self, clear_color: Color) {
        self.clear_color = clear_color;
    }

    #[must_use]
    pub const fn with_clear_color(mut self, clear_color: Color) -> Self {
        self.clear_color = clear_color;
        self
    }

    pub const fn viewport(&self) -> CameraViewport {
        self.viewport
    }

    /// The part of the render target to draw into. An empty rectangle or one
    /// that leaves the target is refused.
    pub fn set_viewport(&mut self, viewport: CameraViewport) -> Result<(), Camera3DError> {
        if !acacia_render::engine::camera_viewport_is_inside_target(viewport) {
            return Err(Camera3DError::ViewportOutOfRange);
        }
        self.viewport = viewport;
        Ok(())
    }

    /// [`Self::set_viewport`] on a camera being built.
    pub fn with_viewport(mut self, viewport: CameraViewport) -> Result<Self, Camera3DError> {
        self.set_viewport(viewport)?;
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

    pub const fn environment_effects(&self) -> acacia_render::EnvironmentEffects {
        self.environment_effects
    }

    pub fn set_environment_effects(&mut self, environment_effects: acacia_render::EnvironmentEffects) {
        self.environment_effects = environment_effects;
    }

    #[must_use]
    pub const fn with_environment_effects(mut self, environment_effects: acacia_render::EnvironmentEffects) -> Self {
        self.environment_effects = environment_effects;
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

    pub fn projection_matrix(&self) -> Matrix4x4 {
        let CameraLens {
            field_of_view,
            near_clip,
            far_clip,
            ..
        } = self.lens;
        let aspect = self.projection.aspect;
        match self.projection.projection_type {
            ProjectionType::Perspective => perspective(field_of_view, aspect, near_clip, far_clip).to_script(),
            ProjectionType::Orthographic => {
                let half_height = self.projection.orthographic_size * 0.5;
                let half_width = half_height * aspect;
                orthographic(-half_width, half_width, -half_height, half_height, near_clip, far_clip).to_script()
            }
        }
    }

    pub fn view_matrix(&self, transform: &WorldTransform3D) -> Matrix4x4 {
        let forward = transform.rotation().to_glam() * Vec3::Z;
        let up = transform.rotation().to_glam() * Vec3::Y;
        look_at_mat4(
            transform.position().to_glam(),
            transform.position().to_glam() + forward,
            up,
        )
        .to_script()
    }

    pub fn frustum(&self, transform: &WorldTransform3D) -> Frustum {
        Frustum::from_view_proj(self.view_matrix(transform) * self.projection_matrix())
    }

    /// Build the world-space ray through a screen point (pixels, top-left
    /// origin): origin on the near plane, normalized direction into the scene.
    fn pixel_ray(
        &self,
        transform: &WorldTransform3D,
        screen_point: Vec2,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<Ray, Camera3DError> {
        if !screen_point.is_finite() {
            return Err(Camera3DError::NonFiniteInput);
        }
        if !viewport_width.is_finite()
            || !viewport_height.is_finite()
            || viewport_width <= 0.0
            || viewport_height <= 0.0
        {
            return Err(Camera3DError::InvalidViewport);
        }
        let ndc_x = screen_point.x / viewport_width * 2.0 - 1.0;
        let ndc_y = 1.0 - screen_point.y / viewport_height * 2.0;

        let vp = (self.view_matrix(transform) * self.projection_matrix()).to_glam();
        if vp.determinant().abs() < 1e-10 {
            return Err(Camera3DError::SingularViewProjection);
        }
        let inv_vp = vp.inverse();

        let near_h = inv_vp * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let far_h = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        if near_h.w.abs() < 1e-6 || far_h.w.abs() < 1e-6 {
            return Err(Camera3DError::DegenerateProjection);
        }
        let a = near_h.truncate() / near_h.w;
        let b = far_h.truncate() / far_h.w;

        let (origin, toward) = if a.distance_squared(transform.position().to_glam())
            <= b.distance_squared(transform.position().to_glam())
        {
            (a, b)
        } else {
            (b, a)
        };
        Ray::try_new(origin.to_script(), (toward - origin).to_script()).ok_or(Camera3DError::DegenerateRay)
    }

    /// Project a world-space point to screen coordinates (pixels, top-left
    /// origin). The result's `z` is view-space depth in world units (distance
    /// along the camera's forward axis, positive in front of the camera).
    /// Round-trips with [`Self::screen_to_world_point`].
    pub fn world_to_screen_point(
        &self,
        transform: &WorldTransform3D,
        world_point: Vector3,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<Vector3, Camera3DError> {
        if !world_point.is_finite() {
            return Err(Camera3DError::NonFiniteInput);
        }
        if !viewport_width.is_finite()
            || !viewport_height.is_finite()
            || viewport_width <= 0.0
            || viewport_height <= 0.0
        {
            return Err(Camera3DError::InvalidViewport);
        }
        let vp = (self.view_matrix(transform) * self.projection_matrix()).to_glam();
        let clip = vp * world_point.to_glam().extend(1.0);
        if clip.w.abs() < 1e-6 {
            return Err(Camera3DError::PointAtCameraPlane);
        }
        let ndc_x = clip.x / clip.w;
        let ndc_y = clip.y / clip.w;
        let screen_x = (ndc_x + 1.0) * 0.5 * viewport_width;
        let screen_y = (1.0 - ndc_y) * 0.5 * viewport_height;
        let forward = transform.rotation().to_glam() * Vec3::Z;
        let depth = (world_point.to_glam() - transform.position().to_glam()).dot(forward);
        Ok(Vector3::new(screen_x, screen_y, depth))
    }

    /// Unproject a screen-space point (pixels, top-left origin) to world
    /// coordinates. `screen_point.z` is view-space depth in world units: the
    /// returned point lies on the ray through the pixel, at that distance
    /// along the camera's forward axis (`z = 0` is the camera plane).
    /// Round-trips with [`Self::world_to_screen_point`].
    pub fn screen_to_world_point(
        &self,
        transform: &WorldTransform3D,
        screen_point: Vector3,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<Vector3, Camera3DError> {
        if !screen_point.is_finite() {
            return Err(Camera3DError::NonFiniteInput);
        }
        let ray = self.pixel_ray(
            transform,
            screen_point.to_glam().truncate(),
            viewport_width,
            viewport_height,
        )?;
        let forward = transform.rotation().to_glam() * Vec3::Z;
        let depth_at_origin = (ray.origin().to_glam() - transform.position().to_glam()).dot(forward);
        let depth_rate = ray.direction().dot(forward.to_script());
        if depth_rate.abs() < 1e-6 {
            return Err(Camera3DError::RayParallelToCameraPlane);
        }
        Ok(ray.origin() + ray.direction() * ((screen_point.z - depth_at_origin) / depth_rate))
    }

    /// Build a world-space picking ray through a screen point (pixels,
    /// top-left origin). The ray origin lies on the near plane and its
    /// direction is normalized, pointing into the scene.
    pub fn screen_point_to_ray(
        &self,
        transform: &WorldTransform3D,
        screen_point: Vector2,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<Ray, Camera3DError> {
        self.pixel_ray(transform, screen_point.to_glam(), viewport_width, viewport_height)
    }

    /// The focal length in millimetres that gives the lens's sensor its
    /// vertical field of view. An orthographic camera keeps it unused.
    pub fn focal_length(&self) -> f32 {
        self.lens.focal_length_for_fov(self.lens.field_of_view)
    }

    /// Set the lens's field of view to the one a focal length in millimetres,
    /// finite and positive, gives its sensor.
    pub fn set_focal_length(&mut self, focal_length: f32) -> Result<(), Camera3DError> {
        let focal_length = positive(focal_length, Camera3DError::FocalLengthOutOfRange)?;
        let field_of_view = self.lens.fov_for_focal_length(focal_length);
        self.lens = self
            .lens
            .with_field_of_view(field_of_view)
            .checked()
            .map_err(|_| Camera3DError::FocalLengthOutOfRange)?;
        Ok(())
    }

    /// How long the shutter is open this frame: the authored shutter time, cut
    /// to the frame interval when one is known, since a shutter cannot stay
    /// open longer than the frame it exposes.
    pub(crate) fn effective_shutter_time(&self, frame_interval: Option<f32>) -> f32 {
        frame_interval.map_or(self.shutter_time, |interval| self.shutter_time.min(interval))
    }

    /// The exposure value the lens aperture, the shutter time cut to
    /// `frame_interval` and the ISO give, which Physical exposure renders at.
    /// `None` while those values cannot make one: a zero aperture, say.
    pub(crate) fn physical_ev100_internal(&self, frame_interval: Option<f32>) -> Option<f32> {
        let ev100 = ExposureSettings::ev100_from_aperture_shutter_iso(
            self.lens.aperture,
            self.effective_shutter_time(frame_interval),
            self.iso,
        );
        ev100.is_finite().then_some(ev100)
    }
}

/// The interval a camera's shutter is cut to: how long the last frame took,
/// once the clock has measured one.
pub fn shutter_frame_interval(time: Option<&Time>) -> Option<f32> {
    time.map(Time::delta_time)
        .filter(|interval| interval.is_finite() && *interval > 0.0)
}

/// Build the neutral [`CurrentRenderView`] contract from an authored 3D camera.
///
/// `CurrentRenderView` is owned by the dimension-neutral render core, so the
/// 3D constructor is a free function here rather than an inherent method.
pub fn current_render_view_from_camera_3d(
    entity: Entity,
    camera: &Camera3D,
    transform: &WorldTransform3D,
    target_texture: Option<u64>,
) -> CurrentRenderView {
    CurrentRenderView::new(
        Some(entity),
        RenderViewSpace::World3D,
        (camera.view_matrix(transform) * camera.projection_matrix()).to_glam(),
        transform.rotation().to_glam(),
        target_texture,
    )
}

#[cfg(test)]
#[path = "tests/camera3d/exposure_tests/mod.rs"]
mod exposure_tests;

#[cfg(test)]
#[path = "tests/camera3d/mod.rs"]
mod tests;

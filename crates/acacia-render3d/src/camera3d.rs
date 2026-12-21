use std::collections::HashMap;

use acacia_app::Time;
use acacia_core::{Entity, Frustum};
use acacia_ecs::{Active, Component, Resource, World, WorldTransform3D};
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3};

use crate::camera_effects::CameraEffects;
use crate::camera_lens::CameraLens;
use crate::camera_selection3d::ExclusiveCamera3D;
use crate::exposure::ExposureSettings;

use acacia_render::camera::{
    AcaciaRenderer3DId, CameraClearMode, CameraRenderType, CameraViewport, CurrentRenderView, RenderViewSpace,
};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type")]
pub enum ProjectionType {
    Perspective {
        fov_y: f32,
        aspect: f32,
        near: f32,
        far: f32,
    },
    Orthographic {
        left: f32,
        right: f32,
        bottom: f32,
        top: f32,
        near: f32,
        far: f32,
    },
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
/// inspector lays a camera out: framing, the lens and shutter, exposure, the
/// lens effects, then whether it draws and when, then what it clears to, then
/// where it draws and what it sees, then the renderer it draws with.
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
    #[serde(rename = "projection")]
    #[node_component(rename = "Projection", group = ProjectionType)]
    pub(crate) projection_type: ProjectionType,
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
    /// The lens effects the camera draws with, when its renderer has the
    /// features that draw them.
    #[serde(default)]
    #[node_component(rename = "Effects", group = CameraEffects)]
    pub(crate) effects: CameraEffects,
    #[node_component(rename = "Priority")]
    pub(crate) priority: i32,
    #[node_component(rename = "ClearMode")]
    pub(crate) clear_mode: CameraClearMode,
    #[node_component(rename = "RenderType")]
    pub(crate) render_type: CameraRenderType,
    #[node_component(rename = "ClearColor", group = acacia_render::camera::ClearColorKeys)]
    pub(crate) clear_color: [f32; 4],
    #[node_component(rename = "Viewport", group = CameraViewport)]
    pub(crate) viewport: CameraViewport,
    #[node_component(rename = "CullingMask", default = u32::MAX, attribute = "RenderLayers")]
    pub(crate) culling_mask: u32,
    #[node_component(rename = "ZoneLayers", default = u32::MAX, attribute = "ZoneLayers")]
    pub(crate) zone_layers: u32,
    #[node_component(rename = "TargetTexture", group = acacia_render::render_texture_asset::RenderTextureAssetField)]
    pub(crate) target_texture: u64,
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
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity) {
            viewports.insert(entity, camera.viewport.sanitized());
        }
    });
}

impl acacia_render::render_texture_asset::RenderTextureCamera for Camera3D {
    fn target_texture(&self) -> u64 {
        self.target_texture
    }
    fn set_target_texture(&mut self, handle: u64) {
        self.target_texture = handle;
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
            projection_type: ProjectionType::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1000.0,
            },
            lens: CameraLens::default(),
            shutter_time: DEFAULT_SHUTTER_TIME,
            iso: DEFAULT_ISO,
            exposure: ExposureSettings::default(),
            effects: CameraEffects::NONE,
            priority: 0,
            clear_mode: CameraClearMode::Sky,
            environment_effects: acacia_render::EnvironmentEffects::ALL,
            render_type: CameraRenderType::Base,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            viewport: CameraViewport::FULL,
            culling_mask: u32::MAX,
            zone_layers: u32::MAX,
            target_texture: 0,
            renderer: AcaciaRenderer3DId::default(),
            zone_anchor: None,
        }
    }
}

impl Camera3D {
    pub const fn projection_type(&self) -> ProjectionType {
        self.projection_type
    }

    pub fn set_projection_type(&mut self, projection_type: ProjectionType) {
        self.projection_type = projection_type;
    }

    #[must_use]
    pub const fn with_projection_type(mut self, projection_type: ProjectionType) -> Self {
        self.projection_type = projection_type;
        self
    }

    pub const fn lens(&self) -> CameraLens {
        self.lens
    }

    pub fn set_lens(&mut self, lens: CameraLens) {
        self.lens = lens;
    }

    #[must_use]
    pub const fn with_lens(mut self, lens: CameraLens) -> Self {
        self.lens = lens;
        self
    }

    pub const fn shutter_time(&self) -> f32 {
        self.shutter_time
    }

    pub fn set_shutter_time(&mut self, shutter_time: f32) {
        self.shutter_time = shutter_time;
    }

    #[must_use]
    pub const fn with_shutter_time(mut self, shutter_time: f32) -> Self {
        self.shutter_time = shutter_time;
        self
    }

    pub const fn iso(&self) -> f32 {
        self.iso
    }

    pub fn set_iso(&mut self, iso: f32) {
        self.iso = iso;
    }

    #[must_use]
    pub const fn with_iso(mut self, iso: f32) -> Self {
        self.iso = iso;
        self
    }

    pub const fn exposure(&self) -> ExposureSettings {
        self.exposure
    }

    pub fn set_exposure(&mut self, exposure: ExposureSettings) {
        self.exposure = exposure;
    }

    #[must_use]
    pub const fn with_exposure(mut self, exposure: ExposureSettings) -> Self {
        self.exposure = exposure;
        self
    }

    pub const fn effects(&self) -> CameraEffects {
        self.effects
    }

    pub fn set_effects(&mut self, effects: CameraEffects) {
        self.effects = effects;
    }

    #[must_use]
    pub const fn with_effects(mut self, effects: CameraEffects) -> Self {
        self.effects = effects;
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

    pub const fn clear_color(&self) -> [f32; 4] {
        self.clear_color
    }

    pub fn set_clear_color(&mut self, clear_color: [f32; 4]) {
        self.clear_color = clear_color;
    }

    #[must_use]
    pub const fn with_clear_color(mut self, clear_color: [f32; 4]) -> Self {
        self.clear_color = clear_color;
        self
    }

    pub const fn viewport(&self) -> CameraViewport {
        self.viewport
    }

    pub fn set_viewport(&mut self, viewport: CameraViewport) {
        self.viewport = viewport;
    }

    #[must_use]
    pub const fn with_viewport(mut self, viewport: CameraViewport) -> Self {
        self.viewport = viewport;
        self
    }

    pub const fn culling_mask(&self) -> u32 {
        self.culling_mask
    }

    pub fn set_culling_mask(&mut self, culling_mask: u32) {
        self.culling_mask = culling_mask;
    }

    #[must_use]
    pub const fn with_culling_mask(mut self, culling_mask: u32) -> Self {
        self.culling_mask = culling_mask;
        self
    }

    pub const fn zone_layers(&self) -> u32 {
        self.zone_layers
    }

    pub fn set_zone_layers(&mut self, zone_layers: u32) {
        self.zone_layers = zone_layers;
    }

    #[must_use]
    pub const fn with_zone_layers(mut self, zone_layers: u32) -> Self {
        self.zone_layers = zone_layers;
        self
    }

    pub const fn target_texture(&self) -> u64 {
        self.target_texture
    }

    pub fn set_target_texture(&mut self, target_texture: u64) {
        self.target_texture = target_texture;
    }

    #[must_use]
    pub const fn with_target_texture(mut self, target_texture: u64) -> Self {
        self.target_texture = target_texture;
        self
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

    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection_type {
            ProjectionType::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => perspective(fov_y, aspect, near, far),
            ProjectionType::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => orthographic(left, right, bottom, top, near, far),
        }
    }

    pub fn view_matrix(&self, transform: &WorldTransform3D) -> Mat4 {
        let forward = transform.rotation() * Vec3::Z;
        let up = transform.rotation() * Vec3::Y;
        look_at_mat4(transform.position(), transform.position() + forward, up)
    }

    pub fn frustum(&self, transform: &WorldTransform3D) -> Frustum {
        Frustum::from_view_proj(self.projection_matrix() * self.view_matrix(transform))
    }

    pub fn near(&self) -> f32 {
        match self.projection_type {
            ProjectionType::Perspective { near, .. } | ProjectionType::Orthographic { near, .. } => near,
        }
    }

    pub fn far(&self) -> f32 {
        match self.projection_type {
            ProjectionType::Perspective { far, .. } | ProjectionType::Orthographic { far, .. } => far,
        }
    }

    /// The focal length in millimetres the lens sensor and the vertical field
    /// of view give a perspective camera. An orthographic camera has none.
    pub fn focal_length(&self) -> Option<f32> {
        match self.projection_type {
            ProjectionType::Perspective { fov_y, .. } => Some(self.lens.focal_length_for_fov(fov_y)),
            ProjectionType::Orthographic { .. } => None,
        }
    }

    /// Frame a perspective camera by focal length in millimetres: the field of
    /// view becomes the one that focal length gives the lens sensor. The field
    /// of view stays the stored value, so an orthographic camera is unchanged.
    pub fn set_focal_length(&mut self, focal_length: f32) {
        if let ProjectionType::Perspective { fov_y, .. } = &mut self.projection_type {
            *fov_y = self.lens.fov_for_focal_length(focal_length);
        }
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
    time.map(Time::delta_secs)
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
) -> CurrentRenderView {
    CurrentRenderView::new(
        Some(entity),
        RenderViewSpace::World3D,
        camera.projection_matrix() * camera.view_matrix(transform),
        transform.rotation(),
        (camera.target_texture != 0).then_some(camera.target_texture),
    )
}

#[cfg(test)]
#[path = "tests/camera3d/exposure_tests/mod.rs"]
mod exposure_tests;

#[cfg(test)]
#[path = "tests/camera3d/mod.rs"]
mod tests;

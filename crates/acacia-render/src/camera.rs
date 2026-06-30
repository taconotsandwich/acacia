use acacia_core::Entity;
use acacia_ecs::{Component, GlobalTransform3D, Resource, World};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::HashMap;

/// Projection mode for a camera.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type")]
pub enum Projection {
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

/// How a camera initializes its render target before scene rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraClearMode {
    #[default]
    Skybox,
    SolidColor,
    DepthOnly,
    DontClear,
}

/// How a camera participates in a camera stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraRenderType {
    #[default]
    Base,
    Overlay,
}

/// Normalized viewport rectangle for a camera.
///
/// Values are relative to the frame target: (0, 0, 1, 1) renders to the full
/// target, while (0.5, 0, 0.5, 1) renders to the right half.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CameraViewport {
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    pub fn sanitized(self) -> Self {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
        {
            return Self::FULL;
        }

        let x = self.x.clamp(0.0, 1.0);
        let y = self.y.clamp(0.0, 1.0);
        let width = if self.width > 0.0 { self.width } else { 1.0 };
        let height = if self.height > 0.0 { self.height } else { 1.0 };
        let width = width.min(1.0 - x);
        let height = height.min(1.0 - y);

        if width <= 0.0 || height <= 0.0 {
            return Self::FULL;
        }

        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn pixel_rect(self, target_width: u32, target_height: u32) -> CameraViewportPixels {
        let target_width = target_width.max(1);
        let target_height = target_height.max(1);
        let sanitized = self.sanitized();

        let left = (sanitized.x * target_width as f32)
            .floor()
            .clamp(0.0, target_width.saturating_sub(1) as f32) as u32;
        let top = (sanitized.y * target_height as f32)
            .floor()
            .clamp(0.0, target_height.saturating_sub(1) as f32) as u32;
        let right = ((sanitized.x + sanitized.width) * target_width as f32)
            .ceil()
            .clamp((left + 1) as f32, target_width as f32) as u32;
        let bottom = ((sanitized.y + sanitized.height) * target_height as f32)
            .ceil()
            .clamp((top + 1) as f32, target_height as f32) as u32;

        CameraViewportPixels {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub fn aspect(self, target_width: u32, target_height: u32) -> f32 {
        let rect = self.pixel_rect(target_width, target_height);
        rect.width as f32 / rect.height.max(1) as f32
    }
}

impl Default for CameraViewport {
    fn default() -> Self {
        Self::FULL
    }
}

/// Pixel viewport rectangle derived from a normalized camera viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraViewportPixels {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub type CameraViewportProvider =
    fn(world: &World, viewports: &mut HashMap<Entity, CameraViewport>);
pub type CameraTargetValidator = fn(world: &World, target: Entity) -> bool;

#[derive(Default)]
pub struct CameraViewportProviders {
    viewport_providers: Vec<CameraViewportProvider>,
    target_validators: Vec<CameraTargetValidator>,
}

impl Resource for CameraViewportProviders {}

impl CameraViewportProviders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_viewport_provider(&mut self, provider: CameraViewportProvider) {
        self.viewport_providers.push(provider);
    }

    pub fn register_target_validator(&mut self, validator: CameraTargetValidator) {
        self.target_validators.push(validator);
    }

    pub fn collect_viewports(
        &self,
        world: &World,
        viewports: &mut HashMap<Entity, CameraViewport>,
    ) {
        for provider in &self.viewport_providers {
            provider(world, viewports);
        }
    }

    pub fn is_target_camera(&self, world: &World, target: Entity) -> bool {
        self.target_validators
            .iter()
            .any(|validator| validator(world, target))
    }
}

/// Camera3D component. Attached to an entity with GlobalTransform3D.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Component)]
pub struct Camera3D {
    pub projection: Projection,
    pub priority: i32,
    pub enabled: bool,
    pub clear_mode: CameraClearMode,
    pub clear_color: [f32; 4],
    pub render_type: CameraRenderType,
    pub viewport: CameraViewport,
    pub culling_mask: u32,
    /// Native RenderTexture handle bits. Zero means render to the frame target.
    pub target_texture: u64,
}

/// Camera3D currently being rendered by the render pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentRenderCamera {
    pub entity: Option<Entity>,
    pub is_main: bool,
    pub target_texture: Option<u64>,
}

impl Resource for CurrentRenderCamera {}

pub fn collect_camera_viewports(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    viewports.clear();
    world.query_each::<(Entity, &Camera3D), ()>(|(entity, camera)| {
        viewports.insert(entity, camera.viewport.sanitized());
    });
    if let Some(providers) = world.get_resource::<CameraViewportProviders>() {
        providers.collect_viewports(world, viewports);
    }
}

pub fn is_camera_target(world: &World, target: Entity) -> bool {
    world.get_component::<Camera3D>(target).is_some()
        || world
            .get_resource::<CameraViewportProviders>()
            .is_some_and(|providers| providers.is_target_camera(world, target))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderViewSpace {
    World3D,
    World2D,
}

/// View-projection state for the view currently being rendered.
///
/// Render backends publish this resource from their camera adapters. Consumers
/// such as world-space UI should read this neutral view contract instead of
/// branching on authored camera component types.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderView {
    pub entity: Option<Entity>,
    pub space: RenderViewSpace,
    pub view_projection: Mat4,
    pub camera_rotation: Quat,
    pub target_texture: Option<u64>,
}

impl CurrentRenderView {
    pub fn from_camera3d(entity: Entity, camera: &Camera3D, transform: &GlobalTransform3D) -> Self {
        Self {
            entity: Some(entity),
            space: RenderViewSpace::World3D,
            view_projection: camera.projection_matrix() * camera.view_matrix(transform),
            camera_rotation: transform.rotation,
            target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
        }
    }
}

impl Resource for CurrentRenderView {}

/// Effective output clear state for the camera currently being rendered.
///
/// This is derived from the camera stack rules before graph execution. Render
/// features use it when component values alone are not enough, such as overlay
/// cameras whose color clear is suppressed by the stack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderCameraOutput {
    pub clear_mode: CameraClearMode,
    pub clears_color: bool,
    pub clears_depth: bool,
    pub draws_skybox: bool,
}

impl Resource for CurrentRenderCameraOutput {}

/// Explicit base-camera to overlay-camera stack assignments.
///
/// Base cameras render in priority order. Overlay cameras only render when
/// assigned to a base camera stack, and then render in the stack order after
/// that base camera.
#[derive(Debug, Default, Clone)]
pub struct CameraOverlayStack {
    overlays_by_base: HashMap<Entity, Vec<Entity>>,
}

impl Resource for CameraOverlayStack {}

impl CameraOverlayStack {
    pub fn overlays(&self, base: Entity) -> &[Entity] {
        self.overlays_by_base
            .get(&base)
            .map(Vec::as_slice)
            .unwrap_or(&[])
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
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1000.0,
            },
            priority: 0,
            enabled: true,
            clear_mode: CameraClearMode::Skybox,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            render_type: CameraRenderType::Base,
            viewport: CameraViewport::FULL,
            culling_mask: u32::MAX,
            target_texture: 0,
        }
    }
}

impl Camera3D {
    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection {
            Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => Mat4::perspective_rh(fov_y, aspect, near, far),
            Projection::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => Mat4::orthographic_rh(left, right, bottom, top, near, far),
        }
    }

    pub fn view_matrix(&self, transform: &GlobalTransform3D) -> Mat4 {
        // Local +Z is the node's forward direction (matches the C#
        // Transform3D.Forward convention); the camera looks along it.
        let forward = transform.rotation * Vec3::Z;
        let up = transform.rotation * Vec3::Y;
        Mat4::look_at_rh(transform.position, transform.position + forward, up)
    }

    pub fn frustum(&self, transform: &GlobalTransform3D) -> Frustum {
        let view = self.view_matrix(transform);
        let proj = self.projection_matrix();
        Frustum::from_view_proj(proj * view)
    }

    pub fn near(&self) -> f32 {
        match self.projection {
            Projection::Perspective { near, .. } => near,
            Projection::Orthographic { near, .. } => near,
        }
    }

    pub fn far(&self) -> f32 {
        match self.projection {
            Projection::Perspective { far, .. } => far,
            Projection::Orthographic { far, .. } => far,
        }
    }
}

/// Six clip planes in world space, normals pointing inward.
#[derive(Debug, Clone)]
pub struct Frustum {
    pub planes: [Vec4; 6],
}

impl Frustum {
    /// Build from a combined view-projection matrix (Gribb/Hartmann method).
    pub fn from_view_proj(vp: Mat4) -> Self {
        let row0 = vp.row(0);
        let row1 = vp.row(1);
        let row2 = vp.row(2);
        let row3 = vp.row(3);

        let mut planes = [
            row3 + row0, // left
            row3 - row0, // right
            row3 + row1, // bottom
            row3 - row1, // top
            row3 + row2, // near
            row3 - row2, // far
        ];

        for plane in &mut planes {
            let len = Vec3::new(plane.x, plane.y, plane.z).length();
            if len > 0.0 {
                *plane /= len;
            }
        }

        Self { planes }
    }

    /// Test whether a bounding sphere is at least partially inside the frustum.
    pub fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        for plane in &self.planes {
            let distance = plane.x * center.x + plane.y * center.y + plane.z * center.z + plane.w;
            if distance < -radius {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_camera() -> Camera3D {
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_2,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            ..Default::default()
        }
    }

    fn identity_transform() -> GlobalTransform3D {
        GlobalTransform3D::identity()
    }

    #[test]
    fn viewport_aspect_tracks_target_size() {
        let full = CameraViewport::FULL;
        assert!((full.aspect(1920, 1080) - 1920.0 / 1080.0).abs() < 1.0e-3);
        assert!((full.aspect(800, 600) - 800.0 / 600.0).abs() < 1.0e-3);
        let half = CameraViewport {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        };
        assert!((half.aspect(1000, 1000) - 0.5).abs() < 1.0e-2);
    }

    #[test]
    fn perspective_projection_matrix_is_finite() {
        let cam = default_camera();
        let proj = cam.projection_matrix();
        for i in 0..4 {
            for j in 0..4 {
                assert!(proj.col(i)[j].is_finite());
            }
        }
    }

    #[test]
    fn orthographic_projection_matrix_is_finite() {
        let cam = Camera3D {
            projection: Projection::Orthographic {
                left: -10.0,
                right: 10.0,
                bottom: -10.0,
                top: 10.0,
                near: 0.1,
                far: 100.0,
            },
            ..Default::default()
        };
        let proj = cam.projection_matrix();
        for i in 0..4 {
            for j in 0..4 {
                assert!(proj.col(i)[j].is_finite());
            }
        }
    }

    #[test]
    fn view_matrix_at_origin_looking_pos_z() {
        let cam = default_camera();
        let transform = identity_transform();
        let view = cam.view_matrix(&transform);
        // At identity the camera looks along +Z (the node-forward convention).
        let expected = Mat4::look_at_rh(Vec3::ZERO, Vec3::Z, Vec3::Y);
        for i in 0..4 {
            for j in 0..4 {
                assert!(
                    (view.col(i)[j] - expected.col(i)[j]).abs() < 1e-5,
                    "view[{i}][{j}] = {} != {}",
                    view.col(i)[j],
                    expected.col(i)[j]
                );
            }
        }
    }

    #[test]
    fn near_far_accessors() {
        let cam = default_camera();
        assert_eq!(cam.near(), 0.1);
        assert_eq!(cam.far(), 100.0);
    }

    #[test]
    fn frustum_contains_sphere_inside() {
        let cam = default_camera();
        let transform = identity_transform();
        let frustum = cam.frustum(&transform);
        // Sphere at +5 Z (in front of the camera) should be visible
        assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, 5.0), 1.0));
    }

    #[test]
    fn frustum_rejects_sphere_behind() {
        let cam = default_camera();
        let transform = identity_transform();
        let frustum = cam.frustum(&transform);
        // Sphere behind the camera at -100 Z should be rejected
        assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -100.0), 1.0));
    }

    #[test]
    fn frustum_rejects_sphere_far_left() {
        let cam = default_camera();
        let transform = identity_transform();
        let frustum = cam.frustum(&transform);
        // Sphere far to the left
        assert!(!frustum.contains_sphere(Vec3::new(-1000.0, 0.0, -5.0), 1.0));
    }

    #[test]
    fn frustum_contains_sphere_on_edge() {
        let cam = default_camera();
        let transform = identity_transform();
        let frustum = cam.frustum(&transform);
        // Sphere exactly on the near plane (conservative: should include)
        assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -0.1), 0.5));
    }

    #[test]
    fn frustum_rejects_sphere_beyond_far() {
        let cam = default_camera();
        let transform = identity_transform();
        let frustum = cam.frustum(&transform);
        // Sphere beyond far plane
        assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -200.0), 1.0));
    }

    #[test]
    fn projection_matches_glam_reference() {
        let fov_y = std::f32::consts::FRAC_PI_4;
        let aspect = 16.0 / 9.0;
        let near = 0.1;
        let far = 500.0;
        let cam = Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            },
            ..Default::default()
        };
        let expected = Mat4::perspective_rh(fov_y, aspect, near, far);
        let got = cam.projection_matrix();
        for i in 0..4 {
            for j in 0..4 {
                assert!(
                    (got.col(i)[j] - expected.col(i)[j]).abs() < 1e-6,
                    "proj[{i}][{j}] mismatch"
                );
            }
        }
    }

    #[test]
    fn default_camera_output_metadata_is_full_target() {
        let cam = Camera3D::default();
        assert_eq!(cam.clear_mode, CameraClearMode::Skybox);
        assert_eq!(cam.clear_color, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(cam.viewport, CameraViewport::FULL);
        assert_eq!(cam.culling_mask, u32::MAX);
        assert_eq!(cam.target_texture, 0);
        assert_eq!(cam.render_type, CameraRenderType::Base);
    }

    #[test]
    fn viewport_converts_to_pixel_rect() {
        let viewport = CameraViewport {
            x: 0.25,
            y: 0.5,
            width: 0.5,
            height: 0.25,
        };
        assert_eq!(
            viewport.pixel_rect(1920, 1080),
            CameraViewportPixels {
                x: 480,
                y: 540,
                width: 960,
                height: 270,
            }
        );
    }

    #[test]
    fn viewport_sanitizes_invalid_values_to_full_target() {
        let viewport = CameraViewport {
            x: f32::NAN,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        };
        assert_eq!(viewport.sanitized(), CameraViewport::FULL);
    }

    #[test]
    fn current_camera_output_state_tracks_skybox_clear() {
        let output = CurrentRenderCameraOutput {
            clear_mode: CameraClearMode::Skybox,
            clears_color: true,
            clears_depth: true,
            draws_skybox: true,
        };
        assert_eq!(output.clear_mode, CameraClearMode::Skybox);
        assert!(output.clears_color);
        assert!(output.clears_depth);
        assert!(output.draws_skybox);
    }
}

use acacia_ecs::{GlobalTransform3D, IncludeInactive};
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_render3d::{Camera3D, Projection};
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3};

#[cfg(feature = "editor-package-acacia-ui")]
use super::drawing::draw_projected_polyline;
use super::drawing::{draw_line, project_world_point};
use super::ViewportRenderer;

const EDITOR_GUIDE_LIGHT_POINT: [u8; 4] = [255, 214, 89, 190];
const EDITOR_GUIDE_LIGHT_POINT_SELECTED: [u8; 4] = [255, 235, 140, 255];
const EDITOR_GUIDE_LIGHT_SPOT: [u8; 4] = [255, 160, 64, 190];
const EDITOR_GUIDE_LIGHT_SPOT_SELECTED: [u8; 4] = [255, 190, 110, 255];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL: [u8; 4] = [235, 235, 255, 190];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED: [u8; 4] = [255, 255, 255, 255];

/// World-space radius of the light icon octahedron and the length of the
/// directional/spot direction indicator. Fixed rather than distance-scaled
/// (unlike the selection gizmo in gizmo.rs): a light guide is a sparse
/// authoring marker, not an interactive drag handle.
const LIGHT_ICON_RADIUS: f32 = 0.35;
const LIGHT_DIRECTION_LENGTH: f32 = 0.8;

impl ViewportRenderer {
    pub(super) fn editor_view_projection_3d(&self) -> Option<Mat4> {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        let camera_transform = self.editor_camera.global_transform();
        let camera = self.app.world.get_component::<Camera3D>(self.camera);
        let projection = match camera.as_ref() {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => perspective(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => perspective(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        let view = camera
            .as_ref()
            .map(|camera| camera.view_matrix(&camera_transform))
            .unwrap_or_else(|| {
                look_at_mat4(
                    camera_transform.position,
                    self.editor_camera.target(),
                    camera_transform.rotation * Vec3::Y,
                )
            });
        Some(projection * view)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn draw_canvas3d_rect(
        &self,
        frame: &mut [u8],
        transform: &GlobalTransform3D,
        world_size: [f32; 2],
        view_proj: Mat4,
        color: [u8; 4],
    ) {
        let half_w = world_size[0].max(0.0001) * 0.5;
        let half_h = world_size[1].max(0.0001) * 0.5;
        let local = [
            Vec3::new(-half_w, -half_h, 0.0),
            Vec3::new(half_w, -half_h, 0.0),
            Vec3::new(half_w, half_h, 0.0),
            Vec3::new(-half_w, half_h, 0.0),
        ];
        let points = local.map(|point| {
            let world = transform.position + transform.rotation * (point * transform.scale);
            project_world_point(
                world,
                view_proj,
                self.width.max(1) as f32,
                self.height.max(1) as f32,
            )
        });
        draw_projected_polyline(frame, self.width, self.height, &points, color);
    }

    pub(super) fn draw_camera3d_frustum(
        &self,
        frame: &mut [u8],
        camera: &Camera3D,
        transform: &GlobalTransform3D,
        editor_view_proj: Mat4,
        color: [u8; 4],
    ) {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let camera_view_proj = camera.projection_matrix() * camera.view_matrix(transform);
        let inv = camera_view_proj.inverse();
        let corners = [
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(1.0, -1.0, 1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, 1.0, 1.0),
        ];
        let projected = corners.map(|corner| {
            project_world_point(inv.project_point3(corner), editor_view_proj, width, height)
        });
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (a, b) in EDGES {
            if let (Some(a), Some(b)) = (projected[a], projected[b]) {
                draw_line(frame, self.width, self.height, a, b, color);
            }
        }
    }

    /// Draw a small marker at every light's position (and a direction
    /// indicator for directional/spot lights) so an unlit scene still shows
    /// where lights are (dogfood E15: adding a light gave zero visual
    /// confirmation). 3D-only -- no 2D light component exists in the engine
    /// today, so this skips entirely while the editor camera is in 2D mode.
    pub(super) fn draw_light_guides(&self, frame: &mut [u8]) {
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if self.editor_2d_view_rect().is_some() {
            return;
        }

        let Some(view_proj) = self.editor_view_projection_3d() else {
            return;
        };
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let selected = self.selected_entity();

        self.app
            .world
            .for_each_instance::<PointLight3D>(IncludeInactive, |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_POINT_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_POINT
                };
                self.draw_light_icon(frame, transform.position, view_proj, width, height, color);
            });

        self.app
            .world
            .for_each_instance::<SpotLight3D>(IncludeInactive, |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_SPOT_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_SPOT
                };
                self.draw_light_icon(frame, transform.position, view_proj, width, height, color);
                self.draw_light_direction(frame, &transform, view_proj, width, height, color);
            });

        self.app.world.for_each_instance::<DirectionalLight3D>(
            IncludeInactive,
            |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_DIRECTIONAL
                };
                self.draw_light_icon(frame, transform.position, view_proj, width, height, color);
                self.draw_light_direction(frame, &transform, view_proj, width, height, color);
            },
        );
    }

    /// Small wireframe octahedron ("light bulb" marker) centered on
    /// `position`, following the same project-then-connect-edges template as
    /// `draw_camera3d_frustum` above.
    fn draw_light_icon(
        &self,
        frame: &mut [u8],
        position: Vec3,
        view_proj: Mat4,
        width: f32,
        height: f32,
        color: [u8; 4],
    ) {
        let r = LIGHT_ICON_RADIUS;
        let local = [
            Vec3::new(0.0, r, 0.0),  // 0: +Y pole
            Vec3::new(0.0, -r, 0.0), // 1: -Y pole
            Vec3::new(r, 0.0, 0.0),  // 2: +X equator
            Vec3::new(-r, 0.0, 0.0), // 3: -X equator
            Vec3::new(0.0, 0.0, r),  // 4: +Z equator
            Vec3::new(0.0, 0.0, -r), // 5: -Z equator
        ];
        let projected =
            local.map(|point| project_world_point(position + point, view_proj, width, height));
        // Each pole connects to every equator point; no equator-to-equator
        // edges, matching a standard octahedron wireframe.
        const EDGES: [(usize, usize); 8] = [
            (0, 2),
            (0, 3),
            (0, 4),
            (0, 5),
            (1, 2),
            (1, 3),
            (1, 4),
            (1, 5),
        ];
        for (a, b) in EDGES {
            if let (Some(a), Some(b)) = (projected[a], projected[b]) {
                draw_line(frame, self.width, self.height, a, b, color);
            }
        }
    }

    /// Short indicator from a directional/spot light's position toward where
    /// it points. Local +Z is forward (matches `Camera3D::view_matrix` and the
    /// C# `Transform3D.Forward` convention).
    fn draw_light_direction(
        &self,
        frame: &mut [u8],
        transform: &GlobalTransform3D,
        view_proj: Mat4,
        width: f32,
        height: f32,
        color: [u8; 4],
    ) {
        let forward = transform.rotation * Vec3::Z;
        let tip = transform.position + forward * LIGHT_DIRECTION_LENGTH;
        if let (Some(a), Some(b)) = (
            project_world_point(transform.position, view_proj, width, height),
            project_world_point(tip, view_proj, width, height),
        ) {
            draw_line(frame, self.width, self.height, a, b, color);
        }
    }
}

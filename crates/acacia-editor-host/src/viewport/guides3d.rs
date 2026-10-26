use acacia_ecs::{Active, GlobalTransform3D};
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_render3d::Camera3D;
use glam::{Mat4, Vec3};

use super::camera::view_projection;
use super::drawing::{project_world_point, OverlayMarks};
use super::ViewportRenderer;
use crate::gizmo_geometry;
#[path = "guides3d/lighting.rs"]
mod lighting;

const EDITOR_GUIDE_LIGHT_POINT: [u8; 4] = [255, 214, 89, 190];
const EDITOR_GUIDE_LIGHT_POINT_SELECTED: [u8; 4] = [255, 235, 140, 255];
const EDITOR_GUIDE_LIGHT_SPOT: [u8; 4] = [255, 160, 64, 190];
const EDITOR_GUIDE_LIGHT_SPOT_SELECTED: [u8; 4] = [255, 190, 110, 255];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL: [u8; 4] = [235, 235, 255, 190];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED: [u8; 4] = [255, 255, 255, 255];
const EDITOR_GUIDE_LIGHT_AREA: [u8; 4] = [255, 196, 120, 190];
const EDITOR_GUIDE_LIGHT_AREA_SELECTED: [u8; 4] = [255, 222, 170, 255];

/// World-space radius of the light icon octahedron and the length of the
/// directional/spot direction indicator. Fixed rather than distance-scaled
/// (unlike the selection gizmo in gizmo.rs): a light guide is a sparse
/// authoring marker, not an interactive drag handle.
const LIGHT_ICON_RADIUS: f32 = 0.35;
const LIGHT_DIRECTION_LENGTH: f32 = 0.8;

impl ViewportRenderer {
    /// The view-projection the scene view draws its 3D world with.
    pub(super) fn editor_view_projection_3d(&self) -> Mat4 {
        let (transform, projection) = self.editor_view_camera3d();
        view_projection(&transform, projection)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn draw_canvas3d_rect(
        &self,
        marks: &mut OverlayMarks,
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
        marks.projected_polyline(&points, color);
    }

    pub(super) fn draw_camera3d_frustum(
        &self,
        marks: &mut OverlayMarks,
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
                marks.line(a, b, color);
            }
        }
    }

    /// Draw a small marker at every light's position (and a direction
    /// indicator for directional/spot lights) so an unlit scene still shows
    /// where lights are (dogfood E15: adding a light gave zero visual
    /// confirmation). 3D-only -- no 2D light component exists in the engine
    /// today, so this skips entirely while the editor camera is in 2D mode.
    pub(super) fn draw_light_guides(&self, marks: &mut OverlayMarks) {
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if self.editor_2d_view_rect().is_some() {
            return;
        }

        let view_proj = self.editor_view_projection_3d();
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let selected = self.selected_entity();
        self.draw_baked_lighting_guides(marks, view_proj);

        self.app
            .world
            .for_each_instance::<PointLight3D>(Active, |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_POINT_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_POINT
                };
                self.draw_light_icon(marks, transform.position, view_proj, width, height, color);
            });

        self.app
            .world
            .for_each_instance::<SpotLight3D>(Active, |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_SPOT_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_SPOT
                };
                self.draw_light_icon(marks, transform.position, view_proj, width, height, color);
                self.draw_light_direction(marks, &transform, view_proj, width, height, color);
            });

        self.app
            .world
            .for_each_instance::<DirectionalLight3D>(Active, |entity, _light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED
                } else {
                    EDITOR_GUIDE_LIGHT_DIRECTIONAL
                };
                self.draw_light_icon(marks, transform.position, view_proj, width, height, color);
                self.draw_light_direction(marks, &transform, view_proj, width, height, color);
            });

        // An area light emits from its outline's front face, its +Z; the
        // light takes its size from the component, not the node's scale.
        let area_color = |entity| {
            if Some(entity) == selected {
                EDITOR_GUIDE_LIGHT_AREA_SELECTED
            } else {
                EDITOR_GUIDE_LIGHT_AREA
            }
        };
        self.app
            .world
            .for_each_instance::<RectLight>(Active, |entity, light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = area_color(entity);
                gizmo_geometry::wire_rect(
                    transform.position,
                    transform.rotation,
                    light.size,
                    &mut |from, to| self.draw_world_segment(marks, from, to, view_proj, color),
                );
                self.draw_light_direction(marks, &transform, view_proj, width, height, color);
            });
        self.app
            .world
            .for_each_instance::<DiscLight>(Active, |entity, light| {
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = area_color(entity);
                gizmo_geometry::wire_disc(
                    transform.position,
                    transform.rotation * Vec3::Z,
                    light.radius,
                    &mut |from, to| self.draw_world_segment(marks, from, to, view_proj, color),
                );
                self.draw_light_direction(marks, &transform, view_proj, width, height, color);
            });
    }

    fn draw_world_segment(
        &self,
        marks: &mut OverlayMarks,
        from: Vec3,
        to: Vec3,
        view_proj: Mat4,
        color: [u8; 4],
    ) {
        if let (Some(a), Some(b)) = (
            self.project_to_screen(from, view_proj),
            self.project_to_screen(to, view_proj),
        ) {
            marks.line(a, b, color);
        }
    }

    /// Small wireframe octahedron ("light bulb" marker) centered on
    /// `position`, following the same project-then-connect-edges template as
    /// `draw_camera3d_frustum` above.
    fn draw_light_icon(
        &self,
        marks: &mut OverlayMarks,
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
                marks.line(a, b, color);
            }
        }
    }

    /// Short indicator from a directional/spot light's position toward where
    /// it points. Local +Z is forward (matches `Camera3D::view_matrix` and the
    /// C# `Transform3D.Forward` convention).
    fn draw_light_direction(
        &self,
        marks: &mut OverlayMarks,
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
            marks.line(a, b, color);
        }
    }
}

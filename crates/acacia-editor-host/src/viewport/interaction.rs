use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, IncludeInactive};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_render::ScreenSize;
use acacia_render3d::components::MeshFilter3D;
use acacia_render3d::{Camera3D, Projection};
use glam::camera::rh::proj::directx::perspective;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use glam::Vec2;
use glam::Vec3;

#[cfg(any(test, feature = "test-support"))]
use super::camera::EditorCamera;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::picking2d;
#[cfg(feature = "editor-package-acacia-ui")]
use super::picking3d::ray_canvas3d_world;
use super::picking3d::{camera_ray_through_pixel, ray_aabb_world};
use super::ViewportRenderer;

impl ViewportRenderer {
    /// Test support for direct 3D camera assertions. Production input must go
    /// through the view-level methods so 2D worlds use the 2D editor camera.
    #[cfg(any(test, feature = "test-support"))]
    pub fn camera(&mut self) -> &mut EditorCamera {
        &mut self.editor_camera
    }

    /// Pick the node under viewport pixel `(x, y)` (device-pixel render-buffer
    /// coordinates, origin top-left) by casting the editor-camera ray against
    /// every renderable entity's world-space bounds. Returns the authoring node
    /// id of the nearest hit, or `None` when the ray misses all geometry.
    ///
    /// This is the left-click selection path: the shell maps the returned id
    /// straight to `World.Selection.Set`. No GPU is required: it reads world
    /// transforms and mesh bounds, so it works on the headless/no-adapter path.
    pub fn pick_node_at(&self, x: f32, y: f32) -> Option<String> {
        // 2D surfaces have no mesh geometry to ray-cast; pick sprites and
        // tilemaps in screen space against the editor 2D camera instead.
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            return self.pick_node_at_2d(x, y);
        }

        let (origin, dir) = self.camera_ray(x, y);
        if dir == Vec3::ZERO {
            return None;
        }

        // Snapshot (entity, local AABB) for every entity with a loaded mesh,
        // releasing the world borrow before we query transforms below.
        let mut candidates = Vec::new();
        self.app
            .world
            .for_each_instance::<MeshFilter3D>(IncludeInactive, |entity, filter| {
                // The gizmo axis-handles and the ground grid carry meshes too;
                // never pick the editor overlays.
                if self.gizmo_axes.contains(&entity)
                    || self.gizmo_tips.contains(&entity)
                    || entity == self.grid_entity
                {
                    return;
                }
                if let Some(mesh) = filter.mesh.get() {
                    candidates.push((entity, mesh.bounds.min, mesh.bounds.max));
                }
            });

        let mut nearest: Option<(f32, Entity)> = None;
        for (entity, local_min, local_max) in candidates {
            let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            if let Some(t) = ray_aabb_world(origin, dir, local_min, local_max, &transform) {
                if nearest.is_none_or(|(best, _)| t < best) {
                    nearest = Some((t, entity));
                }
            }
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        {
            self.app.world.for_each_instance::<acacia_ui::UICanvas>(
                IncludeInactive,
                |entity, canvas| {
                    if canvas.mode != acacia_ui::RenderMode::WorldSpace
                        || !self.entity_to_node.contains_key(&entity)
                    {
                        return;
                    }
                    let Some(transform) = self.canvas_world_placement_transform_3d(canvas) else {
                        return;
                    };
                    if let Some(t) = ray_canvas3d_world(origin, dir, &transform, canvas.world_size)
                    {
                        if nearest.is_none_or(|(best, _)| t < best) {
                            nearest = Some((t, entity));
                        }
                    }
                },
            );
        }

        let (_, entity) = nearest?;
        self.entity_to_node.get(&entity).cloned()
    }

    pub fn drop_position_at(&self, x: f32, y: f32) -> [f32; 3] {
        if let Some(position) = self.drop_position_at_2d(x, y) {
            return position;
        }

        let (origin, dir) = self.camera_ray(x, y);
        if dir == Vec3::ZERO {
            return [0.0, 0.0, 0.0];
        }
        if dir.y.abs() > 1.0e-5 {
            let t = -origin.y / dir.y;
            if t.is_finite() && t > 0.0 {
                let point = origin + dir * t;
                return point.to_array();
            }
        }
        (origin + dir * 5.0).to_array()
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn drop_position_at_2d(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        if !(self.editor_2d_view_requested() && self.has_2d_editor_surface()) {
            return None;
        }
        let camera = self
            .app
            .world
            .get_component::<acacia_render2d::Camera2D>(self.editor_camera_2d)
            .map(|camera| *camera)?;
        let cam_position = self.camera2d_position(self.editor_camera_2d);
        let screen = ScreenSize {
            width: self.width,
            height: self.height,
        };
        let ppu = self
            .app
            .world
            .get_resource::<acacia_render2d::PixelsPerUnit>()
            .map(|ppu| *ppu)
            .unwrap_or_default();
        let world =
            acacia_render2d::screen_to_world(&camera, cam_position, Vec2::new(x, y), &screen, &ppu);
        Some([world.x, world.y, 0.0])
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn drop_position_at_2d(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        let _ = (x, y);
        None
    }

    /// Build the world-space ray (origin, normalized direction) through viewport
    /// pixel `(x, y)`, unprojecting through the editor camera's view-projection.
    fn camera_ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        // Match the projection the renderer uses, substituting the live aspect so
        // the ray agrees with what is on screen even between aspect updates.
        let projection = match self.app.world.get_component::<Camera3D>(self.camera) {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => perspective(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => perspective(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        camera_ray_through_pixel(
            &self.editor_camera.global_transform(),
            projection,
            width,
            height,
            x,
            y,
        )
    }

    /// Pick the 2D node under device-pixel render-buffer coordinate `(x, y)` by
    /// unprojecting the point through the editor 2D camera into world space and
    /// hit-testing it against every visible sprite and tilemap. Returns the
    /// authoring node id of the visually-topmost hit (highest `(sort_layer,
    /// order)` in the shared sprite/tilemap draw-order namespace, entity id
    /// breaking ties), or `None` on a miss.
    ///
    /// The editor 2D camera's zoom is configured during `render`; unit tests
    /// call `configure_editor_camera_2d` directly before picking so the
    /// projection here agrees with what is on screen.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn pick_node_at_2d(&self, x: f32, y: f32) -> Option<String> {
        picking2d::pick_node_at(self, x, y)
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn pick_node_at_2d(&self, x: f32, y: f32) -> Option<String> {
        let _ = (x, y);
        None
    }
}

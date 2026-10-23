use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_render::ScreenSize;
use acacia_render3d::components::MeshFilter3D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use glam::Vec2;
use glam::Vec3;

#[cfg(any(test, feature = "test-support"))]
use super::camera::EditorCamera;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::picking2d;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
use super::picking3d::nearest_tilemap3d_hit;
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
    /// coordinates, origin top-left) through the camera the view draws from.
    /// Returns the authoring node id of the hit, or `None` on a miss.
    ///
    /// The 2D view draws its 2D layer over the 3D world, so the layer's
    /// topmost sprite, tilemap or canvas wins there; below it, and in the 3D
    /// view, the ray through the pixel picks the nearest mesh bounds, painted
    /// `Tilemap3D` cell, world canvas or, in the 3D view, sprite quad on the
    /// z = 0 plane.
    ///
    /// This is the left-click selection path: the shell maps the returned id
    /// straight to `World.Selection.Set`. No GPU is required: it reads world
    /// transforms, mesh bounds and tilemap cells, so it works on the
    /// headless/no-adapter path.
    pub fn pick_node_at(&self, x: f32, y: f32) -> Option<String> {
        let view_2d = self.editor_2d_view_active();
        if view_2d {
            if let Some(node) = self.pick_node_at_2d(x, y) {
                return Some(node);
            }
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
            .for_each_instance::<MeshFilter3D>(Active, |entity, filter| {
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

        #[cfg(feature = "editor-package-acacia-tilemap3d")]
        if let Some((t, entity)) = nearest_tilemap3d_hit(&self.app.world, origin, dir) {
            if nearest.is_none_or(|(best, _)| t < best) {
                nearest = Some((t, entity));
            }
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        {
            self.app
                .world
                .for_each_instance::<acacia_ui::UICanvas>(Active, |entity, canvas| {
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
                });
        }

        if !view_2d {
            if let Some((t, entity)) = self.pick_sprite_on_plane(origin, dir) {
                if nearest.is_none_or(|(best, _)| t < best) {
                    nearest = Some((t, entity));
                }
            }
        }

        let (_, entity) = nearest?;
        self.entity_to_node.get(&entity).cloned()
    }

    /// The topmost sprite where the ray crosses the z = 0 plane, with the
    /// distance along the ray.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn pick_sprite_on_plane(&self, origin: Vec3, dir: Vec3) -> Option<(f32, Entity)> {
        let t = -origin.z / dir.z;
        if !t.is_finite() || t < 0.0 {
            return None;
        }
        let point = origin + dir * t;
        picking2d::topmost_sprite_at(self, point.truncate()).map(|entity| (t, entity))
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn pick_sprite_on_plane(&self, origin: Vec3, dir: Vec3) -> Option<(f32, Entity)> {
        let _ = (origin, dir);
        None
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
        if !self.editor_2d_view_active() {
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
    /// pixel `(x, y)` of the camera the view draws its 3D world from.
    pub(super) fn camera_ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        camera_ray_through_pixel(
            self.editor_view_projection_3d(),
            self.width.max(1) as f32,
            self.height.max(1) as f32,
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

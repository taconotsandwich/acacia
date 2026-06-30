use acacia_core::Entity;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::{GlobalTransform3D, LocalTransform3D};
use acacia_render::camera::Camera3D;
use acacia_render::components::MeshFilter;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_render::ScreenSize;
#[cfg(feature = "editor-package-acacia-render2d")]
use glam::Vec2;

use super::camera::{
    projection_status, EDITOR_CAMERA_2D_FALLBACK_ZOOM, EDITOR_CAMERA_CLEAR_COLOR, ZOOM_SENSITIVITY,
};
use super::{ViewportRenderer, ViewportViewMode};

impl ViewportRenderer {
    pub fn runtime_camera_status(&self) -> String {
        let output = format!(
            "{}x{} ({:.2}:1)",
            self.width,
            self.height,
            self.width as f32 / self.height.max(1) as f32
        );
        #[cfg(feature = "editor-package-acacia-render2d")]
        if let Some((entity, camera, position)) = self.active_camera2d() {
            return format!(
                "Camera2D {entity:?} | pos ({:.2}, {:.2}) | priority {} | zoom {:.2} | output {output}",
                position.x, position.y, camera.priority, camera.zoom
            );
        }
        if let Some((entity, camera)) = self.active_camera3d() {
            let rect = camera.viewport.pixel_rect(self.width, self.height);
            return format!(
                "Camera3D {entity:?} | priority {} | {} | viewport {}x{} | output {output}",
                camera.priority,
                projection_status(&camera.projection),
                rect.width,
                rect.height
            );
        }
        let camera2d_count = self.camera2d_count();
        let camera3d_count = self
            .app
            .world
            .iter_all_instances::<Camera3D>()
            .iter()
            .filter(|(entity, _)| *entity != self.camera)
            .count();
        format!(
            "No enabled runtime camera | Camera2D {camera2d_count} | Camera3D {camera3d_count} | output {output}"
        )
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn active_camera2d(&self) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
        self.active_runtime_camera2d()
    }

    fn active_camera3d(&self) -> Option<(Entity, Camera3D)> {
        self.app
            .world
            .iter_all_instances::<Camera3D>()
            .into_iter()
            .filter(|(entity, camera)| *entity != self.camera && camera.enabled)
            .max_by_key(|(_, camera)| camera.priority)
            .map(|(entity, camera)| (entity, camera.clone()))
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn camera2d_count(&self) -> usize {
        self.app
            .world
            .iter_all_instances::<acacia_render2d::Camera2D>()
            .len()
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    fn camera2d_count(&self) -> usize {
        0
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn has_2d_editor_surface(&self) -> bool {
        self.has_authored_camera2d()
            || !self
                .app
                .world
                .iter_all_instances::<acacia_render2d::SpriteRenderer2D>()
                .is_empty()
            || !self
                .app
                .world
                .iter_all_instances::<acacia_tilemap::Tilemap>()
                .is_empty()
            || self.has_world_space_canvas2d()
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn has_2d_editor_surface(&self) -> bool {
        self.has_world_space_canvas2d()
    }

    pub(super) fn has_3d_editor_surface(&self) -> bool {
        self.world_entities.iter().copied().any(|entity| {
            self.app
                .world
                .get_component::<GlobalTransform3D>(entity)
                .is_some()
                || self
                    .app
                    .world
                    .get_component::<LocalTransform3D>(entity)
                    .is_some()
                || self.app.world.get_component::<MeshFilter>(entity).is_some()
                || self.app.world.get_component::<Camera3D>(entity).is_some()
        }) || self.has_world_space_canvas3d()
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn has_world_space_canvas2d(&self) -> bool {
        self.app
            .world
            .iter_all_instances::<acacia_ui::UICanvas>()
            .into_iter()
            .any(|(_, canvas)| {
                canvas.mode == acacia_ui::RenderMode::WorldSpace
                    && self.canvas_has_2d_world_placement(canvas)
            })
    }

    #[cfg(not(feature = "editor-package-acacia-ui"))]
    fn has_world_space_canvas2d(&self) -> bool {
        false
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn has_world_space_canvas3d(&self) -> bool {
        self.app
            .world
            .iter_all_instances::<acacia_ui::UICanvas>()
            .into_iter()
            .any(|(_, canvas)| {
                canvas.mode == acacia_ui::RenderMode::WorldSpace
                    && self.canvas_has_3d_world_placement(canvas)
            })
    }

    #[cfg(not(feature = "editor-package-acacia-ui"))]
    fn has_world_space_canvas3d(&self) -> bool {
        false
    }

    #[cfg(all(
        feature = "editor-package-acacia-render2d",
        feature = "editor-package-acacia-ui"
    ))]
    fn canvas_has_2d_world_placement(&self, canvas: &acacia_ui::UICanvas) -> bool {
        let Some(placement) = canvas.world_placement else {
            return false;
        };
        self.app
            .world
            .get_component::<GlobalTransform2D>(placement)
            .is_some()
            || self
                .app
                .world
                .get_component::<LocalTransform2D>(placement)
                .is_some()
    }

    #[cfg(all(
        not(feature = "editor-package-acacia-render2d"),
        feature = "editor-package-acacia-ui"
    ))]
    fn canvas_has_2d_world_placement(&self, canvas: &acacia_ui::UICanvas) -> bool {
        let _ = canvas;
        false
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn canvas_has_3d_world_placement(&self, canvas: &acacia_ui::UICanvas) -> bool {
        let Some(placement) = canvas.world_placement else {
            return false;
        };
        self.app
            .world
            .get_component::<GlobalTransform3D>(placement)
            .is_some()
            || self
                .app
                .world
                .get_component::<LocalTransform3D>(placement)
                .is_some()
    }

    #[cfg(all(
        feature = "editor-package-acacia-render2d",
        feature = "editor-package-acacia-ui"
    ))]
    pub(super) fn canvas_world_placement_transform_2d(
        &self,
        canvas: &acacia_ui::UICanvas,
    ) -> Option<&GlobalTransform2D> {
        let placement = canvas.world_placement?;
        self.app.world.get_component::<GlobalTransform2D>(placement)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn canvas_world_placement_transform_3d(
        &self,
        canvas: &acacia_ui::UICanvas,
    ) -> Option<&GlobalTransform3D> {
        let placement = canvas.world_placement?;
        self.app.world.get_component::<GlobalTransform3D>(placement)
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn has_authored_camera2d(&self) -> bool {
        self.app
            .world
            .iter_all_instances::<acacia_render2d::Camera2D>()
            .into_iter()
            .any(|(entity, _)| entity != self.editor_camera_2d)
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn editor_2d_view_active(&self) -> bool {
        self.app
            .world
            .get_component::<acacia_render2d::Camera2D>(self.editor_camera_2d)
            .is_some_and(|camera| camera.enabled)
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn editor_2d_view_active(&self) -> bool {
        false
    }

    pub(super) fn editor_2d_view_requested(&self) -> bool {
        self.effective_view_mode() == ViewportViewMode::D2
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn active_runtime_camera2d(
        &self,
    ) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
        self.app
            .world
            .iter_all_instances::<acacia_render2d::Camera2D>()
            .into_iter()
            .filter(|(entity, camera)| *entity != self.editor_camera_2d && camera.enabled)
            .max_by_key(|(_, camera)| camera.priority)
            .map(|(entity, camera)| {
                let position = self.camera2d_position(entity);
                (entity, *camera, position)
            })
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn camera2d_position(&self, entity: Entity) -> Vec2 {
        self.app
            .world
            .get_component::<GlobalTransform2D>(entity)
            .map(|transform| transform.position)
            .or_else(|| {
                self.app
                    .world
                    .get_component::<LocalTransform2D>(entity)
                    .map(|transform| transform.position)
            })
            .unwrap_or(Vec2::ZERO)
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn pixels_per_unit(&self) -> f32 {
        self.app
            .world
            .get_resource::<acacia_render2d::PixelsPerUnit>()
            .copied()
            .unwrap_or_default()
            .0
            .abs()
            .max(f32::EPSILON)
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn seed_editor_camera_2d(&mut self) {
        if self.editor_camera_2d_world_height.is_some() {
            return;
        }

        let ppu = self.pixels_per_unit();
        if let Some((_, camera, position)) = self.active_runtime_camera2d() {
            let zoom = camera.zoom.abs().max(f32::EPSILON);
            self.editor_camera_2d_position = position;
            self.editor_camera_2d_world_height = Some(self.height.max(1) as f32 / (ppu * zoom));
        } else {
            self.editor_camera_2d_position = Vec2::ZERO;
            self.editor_camera_2d_world_height =
                Some(self.height.max(1) as f32 / (ppu * EDITOR_CAMERA_2D_FALLBACK_ZOOM));
        }
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn seed_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn configure_editor_camera_2d(&mut self) {
        if !self.has_2d_editor_surface() {
            self.disable_editor_camera_2d();
            return;
        }

        self.seed_editor_camera_2d();
        let ppu = self.pixels_per_unit();
        let world_height = self
            .editor_camera_2d_world_height
            .unwrap_or_else(|| self.height.max(1) as f32 / (ppu * EDITOR_CAMERA_2D_FALLBACK_ZOOM))
            .max(f32::EPSILON);
        let zoom = self.height.max(1) as f32 / (ppu * world_height);
        let background = self
            .active_runtime_camera2d()
            .map(|(_, camera, _)| camera.background_color)
            .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR);

        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_render2d::Camera2D>(self.editor_camera_2d)
        {
            camera.enabled = true;
            camera.priority = 10_000;
            camera.zoom = zoom;
            camera.background_color = background;
        }
        if let Some(transform) = self
            .app
            .world
            .get_component_mut::<GlobalTransform2D>(self.editor_camera_2d)
        {
            transform.position = self.editor_camera_2d_position;
            transform.rotation = 0.0;
            transform.scale = Vec2::ONE;
        }
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn configure_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn disable_editor_camera_2d(&mut self) {
        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_render2d::Camera2D>(self.editor_camera_2d)
        {
            camera.enabled = false;
        }
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn disable_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn editor_2d_view_rect(&self) -> Option<acacia_render2d::Rect2> {
        let camera = self
            .app
            .world
            .get_component::<acacia_render2d::Camera2D>(self.editor_camera_2d)
            .copied()?;
        if !camera.enabled {
            return None;
        }
        let position = self
            .app
            .world
            .get_component::<GlobalTransform2D>(self.editor_camera_2d)
            .map(|transform| transform.position)?;
        let screen = ScreenSize {
            width: self.width,
            height: self.height,
        };
        let ppu = self
            .app
            .world
            .get_resource::<acacia_render2d::PixelsPerUnit>()
            .copied()
            .unwrap_or_default();
        Some(acacia_render2d::viewport_rect(
            &camera, position, &screen, &ppu,
        ))
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let Some(rect) = self.editor_2d_view_rect() else {
            return;
        };
        let world_per_pixel = rect.height() / self.height.max(1) as f32;
        self.editor_camera_2d_position.x -= dx * world_per_pixel;
        self.editor_camera_2d_position.y += dy * world_per_pixel;
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let _ = (dx, dy);
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn zoom_editor_camera_2d(&mut self, delta: f32) {
        self.seed_editor_camera_2d();
        let factor = (-delta * ZOOM_SENSITIVITY).exp();
        let current = self
            .editor_camera_2d_world_height
            .unwrap_or_else(|| {
                self.height.max(1) as f32
                    / (self.pixels_per_unit() * EDITOR_CAMERA_2D_FALLBACK_ZOOM)
            })
            .max(1.0e-4);
        self.editor_camera_2d_world_height = Some((current * factor).clamp(0.01, 100_000.0));
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn zoom_editor_camera_2d(&mut self, delta: f32) {
        let _ = delta;
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn fly_editor_camera_2d(&mut self, dir: glam::Vec3, dt: f32) {
        if dir == glam::Vec3::ZERO {
            return;
        }
        self.seed_editor_camera_2d();
        let current_height = self.editor_camera_2d_world_height.unwrap_or(10.0).max(0.01);
        let planar = Vec2::new(dir.x, -dir.z);
        if planar != Vec2::ZERO {
            self.editor_camera_2d_position += planar.normalize() * current_height * dt;
        }
        if dir.y != 0.0 {
            let factor = (-dir.y * dt * 2.0).exp();
            self.editor_camera_2d_world_height =
                Some((current_height * factor).clamp(0.01, 100_000.0));
        }
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    pub(super) fn fly_editor_camera_2d(&mut self, dir: glam::Vec3, dt: f32) {
        let _ = (dir, dt);
    }
}

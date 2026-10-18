use acacia_ecs::GlobalTransform3D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_ecs::{Active, GlobalTransform2D};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_render::ScreenSize;
use acacia_render3d::Projection;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use glam::Vec2;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::super::camera::{
    orthographic_view_of, EDITOR_CAMERA_2D_FALLBACK_ZOOM, EDITOR_CAMERA_CLEAR_COLOR,
    ZOOM_SENSITIVITY,
};
use super::super::ViewportRenderer;
use crate::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn editor_2d_view_active(&self) -> bool {
        self.app
            .world
            .query_one::<&acacia_render2d::Camera2D, Active, ()>(self.editor_camera_2d)
            .is_some()
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn editor_2d_view_active(&self) -> bool {
        false
    }

    pub(in crate::viewport) fn editor_2d_view_requested(&self) -> bool {
        self.effective_view_mode() == ViewportViewMode::D2
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn pixels_per_unit(&self) -> f32 {
        self.app
            .world
            .get_resource::<acacia_render2d::PixelsPerUnit>()
            .map(|ppu| *ppu)
            .unwrap_or_default()
            .0
            .abs()
            .max(f32::EPSILON)
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn seed_editor_camera_2d(&mut self) {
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

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn seed_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn configure_editor_camera_2d(&mut self) {
        if !self.editor_2d_view_requested() {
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

        self.app
            .world
            .set_component_enabled::<acacia_render2d::Camera2D>(self.editor_camera_2d, true);
        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_render2d::Camera2D>(self.editor_camera_2d)
        {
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
        self.aim_editor_camera3d();
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn configure_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn disable_editor_camera_2d(&mut self) {
        self.app
            .world
            .set_component_enabled::<acacia_render2d::Camera2D>(self.editor_camera_2d, false);
        self.aim_editor_camera3d();
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn disable_editor_camera_2d(&mut self) {}

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn editor_2d_view_rect(&self) -> Option<acacia_render2d::Rect2> {
        let camera = self
            .app
            .world
            .get_component::<acacia_render2d::Camera2D>(self.editor_camera_2d)
            .map(|camera| *camera)?;
        if !self.editor_2d_view_active() {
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
            .map(|ppu| *ppu)
            .unwrap_or_default();
        Some(acacia_render2d::viewport_rect(
            &camera, position, &screen, &ppu,
        ))
    }

    /// The pose and projection that draw the 3D world under the 2D view's
    /// layer, while the 2D view is active.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn editor_2d_view_camera3d(
        &self,
    ) -> Option<(GlobalTransform3D, Projection)> {
        self.editor_2d_view_rect().map(orthographic_view_of)
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn editor_2d_view_camera3d(
        &self,
    ) -> Option<(GlobalTransform3D, Projection)> {
        None
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let Some(rect) = self.editor_2d_view_rect() else {
            return;
        };
        let world_per_pixel = rect.height() / self.height.max(1) as f32;
        self.editor_camera_2d_position.x -= dx * world_per_pixel;
        self.editor_camera_2d_position.y += dy * world_per_pixel;
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let _ = (dx, dy);
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn zoom_editor_camera_2d(&mut self, delta: f32) {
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

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn zoom_editor_camera_2d(&mut self, delta: f32) {
        let _ = delta;
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn fly_editor_camera_2d(&mut self, dir: glam::Vec3, dt: f32) {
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

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    pub(in crate::viewport) fn fly_editor_camera_2d(&mut self, dir: glam::Vec3, dt: f32) {
        let _ = (dir, dt);
    }
}

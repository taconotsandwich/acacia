macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_editor_host::world_view::view_2d::ViewBounds;
use acacia_render3d::Projection;
use glam::Vec2;

use super::super::ViewportRenderer;
use super::super::camera::{ZOOM_SENSITIVITY, orthographic_view_of};
use acacia_editor_host::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// The view's size in pixels.
    #[doc(hidden)]
    $test_visibility fn view_size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    /// The entity of the editor's 2D camera, when a linked package draws 2D.
    #[doc(hidden)]
    $test_visibility fn editor_camera_2d(&self) -> Option<Entity> {
        self.view_2d.as_ref().map(|view| view.camera())
    }

    /// Where the editor's 2D camera looks on the z = 0 plane.
    #[doc(hidden)]
    $test_visibility fn editor_camera_2d_position(&self) -> Vec2 {
        self.view_2d
            .as_ref()
            .map_or(Vec2::ZERO, |view| view.position())
    }

    /// The world height the editor's 2D camera shows, once it moved.
    #[doc(hidden)]
    $test_visibility fn editor_camera_2d_world_height(&self) -> Option<f32> {
        self.view_2d.as_ref().and_then(|view| view.world_height())
    }

    #[doc(hidden)]
    $test_visibility fn editor_2d_view_active(&self) -> bool {
        self.view_2d
            .as_ref()
            .is_some_and(|view| view.active(&self.app.world))
    }

    #[doc(hidden)]
    $test_visibility fn editor_2d_view_requested(&self) -> bool {
        self.effective_view_mode() == ViewportViewMode::D2
    }

    #[doc(hidden)]
    $test_visibility fn configure_editor_camera_2d(&mut self) {
        if !self.editor_2d_view_requested() {
            self.disable_editor_camera_2d();
            return;
        }
        let size = self.view_size();
        if let Some(view) = self.view_2d.as_mut() {
            view.configure(&mut self.app.world, size);
        }
        self.aim_editor_camera3d();
    }

    #[doc(hidden)]
    $test_visibility fn disable_editor_camera_2d(&mut self) {
        if let Some(view) = self.view_2d.as_mut() {
            view.disable(&mut self.app.world);
        }
        self.aim_editor_camera3d();
    }

    #[doc(hidden)]
    $test_visibility fn editor_2d_view_rect(&self) -> Option<ViewBounds> {
        self.view_2d
            .as_ref()?
            .bounds(&self.app.world, self.view_size())
    }

    /// The pose and projection that draw the 3D world under the 2D view's
    /// layer, while the 2D view is active.
    #[doc(hidden)]
    $test_visibility fn editor_2d_view_camera3d(
        &self,
    ) -> Option<(GlobalTransform3D, Projection)> {
        self.editor_2d_view_rect().map(orthographic_view_of)
    }

    #[doc(hidden)]
    $test_visibility fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let size = self.view_size();
        if let Some(view) = self.view_2d.as_mut() {
            view.pan(&self.app.world, dx, dy, size);
        }
    }

    #[doc(hidden)]
    $test_visibility fn zoom_editor_camera_2d(&mut self, delta: f32) {
        let size = self.view_size();
        if let Some(view) = self.view_2d.as_mut() {
            view.zoom(&self.app.world, (-delta * ZOOM_SENSITIVITY).exp(), size);
        }
    }

    #[doc(hidden)]
    $test_visibility fn fly_editor_camera_2d(&mut self, dir: glam::Vec3, dt: f32) {
        let size = self.view_size();
        if let Some(view) = self.view_2d.as_mut() {
            view.fly(&self.app.world, dir, dt, size);
        }
    }

    /// Centre the 2D view on `center`, showing `height` world units when
    /// given.
    #[doc(hidden)]
    $test_visibility fn frame_editor_camera_2d(&mut self, center: Vec2, height: Option<f32>) {
        let size = self.view_size();
        if let Some(view) = self.view_2d.as_mut() {
            view.frame(&self.app.world, size, center, height);
        }
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

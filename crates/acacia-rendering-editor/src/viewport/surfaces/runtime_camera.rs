macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;

use super::super::ViewportRenderer;

impl ViewportRenderer {
    #[doc(hidden)]
    pub fn runtime_camera_status(&self) -> String {
        let output = format!(
            "{}x{} ({:.2}:1)",
            self.width,
            self.height,
            self.width as f32 / self.height.max(1) as f32
        );
        if let Some(status) = self
            .view_2d
            .as_ref()
            .and_then(|view| view.runtime_camera_status(&self.app.world, &output))
        {
            return status;
        }
        let size = [self.width, self.height];
        if let Some(status) = self
            .view_3d
            .as_ref()
            .and_then(|view| view.runtime_camera_status(&self.app.world, size, &output))
        {
            return status;
        }
        let camera2d_count = self.camera2d_count();
        let camera3d_count = self
            .view_3d
            .as_ref()
            .map_or(0, |view| view.runtime_camera_count(&self.app.world));
        format!(
            "No enabled runtime camera | Camera2D {camera2d_count} | Camera3D {camera3d_count} | output {output}"
        )
    }

    /// The 3D camera the runtime would draw, by the runtime main-camera
    /// rule, ignoring the editor's own camera.
    #[doc(hidden)]
    $test_visibility fn active_camera3d(&self) -> Option<Entity> {
        self.view_3d
            .as_ref()
            .and_then(|view| view.active_camera(&self.app.world))
    }

    /// The authored 2D cameras of the world.
    #[doc(hidden)]
    $test_visibility fn camera2d_count(&self) -> usize {
        self.view_2d
            .as_ref()
            .map_or(0, |view| view.runtime_camera_count(&self.app.world))
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

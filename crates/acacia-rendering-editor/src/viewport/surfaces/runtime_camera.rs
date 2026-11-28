macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_ecs::{Active, IncludeInactive};
use acacia_render3d::Camera3D;

use super::super::ViewportRenderer;
use super::super::camera::projection_status;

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
        if let Some((_entity, camera)) = self.active_camera3d() {
            let rect = camera.viewport.pixel_rect(self.width, self.height);
            return format!(
                "Camera3D | priority {} | {} | viewport {}x{} | output {output}",
                camera.priority,
                projection_status(&camera.projection),
                rect.width,
                rect.height
            );
        }
        let camera2d_count = self.camera2d_count();
        let mut camera3d_count = 0;
        self.app
            .world
            .for_each_instance::<Camera3D>(IncludeInactive, |entity, _| {
                if entity != self.camera {
                    camera3d_count += 1;
                }
            });
        format!(
            "No enabled runtime camera | Camera2D {camera2d_count} | Camera3D {camera3d_count} | output {output}"
        )
    }

    /// The Camera3D the runtime would draw, by the runtime main-camera rule,
    /// ignoring the editor's own camera.
    #[doc(hidden)]
    $test_visibility fn active_camera3d(&self) -> Option<(Entity, Camera3D)> {
        let mut cameras = Vec::new();
        self.app
            .world
            .for_each_instance::<Camera3D>(Active, |entity, camera| {
                if entity != self.camera {
                    cameras.push((entity, camera.clone(), ()));
                }
            });
        acacia_render3d::select_main_camera3d(cameras).map(|(entity, camera, ())| (entity, camera))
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

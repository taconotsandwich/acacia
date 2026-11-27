macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_ecs::{Active, IncludeInactive};
#[cfg(feature = "rendering2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_render3d::Camera3D;
#[cfg(feature = "rendering2d")]
use glam::Vec2;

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
        #[cfg(feature = "rendering2d")]
        if let Some((_entity, camera, position)) = self.active_camera2d() {
            return format!(
                "Camera2D | pos ({:.2}, {:.2}) | priority {} | zoom {:.2} | output {output}",
                position.x, position.y, camera.priority, camera.zoom
            );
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

    #[cfg(feature = "rendering2d")]
    #[doc(hidden)]
    $test_visibility fn active_camera2d(&self) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
        self.active_runtime_camera2d()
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

    #[cfg(feature = "rendering2d")]
    #[doc(hidden)]
    $test_visibility fn camera2d_count(&self) -> usize {
        // Exclude the editor's own hidden 2D navigation camera, mirroring the
        // filter every other census in this file already applies (`active_camera3d`,
        // `runtime_camera_status`'s inline Camera3D fallback, `active_runtime_camera2d`).
        // Without it, a pure-3D scene with zero authored Camera2D nodes still
        // reported "Camera2D 1" here (finding E18).
        let mut count = 0;
        self.app
            .world
            .for_each_instance::<acacia_render2d::Camera2D>(IncludeInactive, |entity, _| {
                if entity != self.editor_camera_2d {
                    count += 1;
                }
            });
        count
    }

    #[cfg(not(feature = "rendering2d"))]
    #[doc(hidden)]
    $test_visibility fn camera2d_count(&self) -> usize {
        0
    }

    #[cfg(feature = "rendering2d")]
    #[doc(hidden)]
    $test_visibility fn active_runtime_camera2d(
        &self,
    ) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
        let mut cameras = Vec::new();
        self.app
            .world
            .for_each_instance::<acacia_render2d::Camera2D>(Active, |entity, camera| {
                if entity != self.editor_camera_2d {
                    cameras.push((entity, *camera, ()));
                }
            });
        let (entity, camera, ()) = acacia_render2d::select_active_camera2d(cameras)?;
        let position = self.camera2d_position(entity);
        Some((entity, camera, position))
    }

    #[cfg(feature = "rendering2d")]
    #[doc(hidden)]
    $test_visibility fn camera2d_position(&self, entity: Entity) -> Vec2 {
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
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

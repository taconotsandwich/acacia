use acacia_core::Entity;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_render3d::Camera3D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use glam::Vec2;

use super::super::camera::projection_status;
use super::super::ViewportRenderer;

impl ViewportRenderer {
    pub fn runtime_camera_status(&self) -> String {
        let output = format!(
            "{}x{} ({:.2}:1)",
            self.width,
            self.height,
            self.width as f32 / self.height.max(1) as f32
        );
        #[cfg(feature = "editor-package-acacia-rendering2d")]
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

    #[cfg(feature = "editor-package-acacia-rendering2d")]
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

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn camera2d_count(&self) -> usize {
        // Exclude the editor's own hidden 2D navigation camera, mirroring the
        // filter every other census in this file already applies (`active_camera3d`,
        // `runtime_camera_status`'s inline Camera3D fallback, `active_runtime_camera2d`).
        // Without it, a pure-3D scene with zero authored Camera2D nodes still
        // reported "Camera2D 1" here (finding E18).
        self.app
            .world
            .iter_all_instances::<acacia_render2d::Camera2D>()
            .into_iter()
            .filter(|(entity, _)| *entity != self.editor_camera_2d)
            .count()
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn camera2d_count(&self) -> usize {
        0
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn active_runtime_camera2d(
        &self,
    ) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
        let (entity, camera, ()) = acacia_render2d::select_active_camera2d(
            self.app
                .world
                .iter_all_instances::<acacia_render2d::Camera2D>()
                .into_iter()
                .filter(|(entity, _)| *entity != self.editor_camera_2d)
                .map(|(entity, camera)| (entity, *camera, ())),
        )?;
        let position = self.camera2d_position(entity);
        Some((entity, camera, position))
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(in crate::viewport) fn camera2d_position(&self, entity: Entity) -> Vec2 {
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

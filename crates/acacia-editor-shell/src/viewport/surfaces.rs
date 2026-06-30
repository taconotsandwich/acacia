use acacia_core::Entity;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::{GlobalTransform3D, LocalTransform3D};
use acacia_render::camera::Camera3D;
use acacia_render::components::MeshFilter;
#[cfg(feature = "editor-package-acacia-render2d")]
use glam::Vec2;

#[path = "surfaces/editor_2d.rs"]
mod editor_2d;

use super::camera::projection_status;
use super::ViewportRenderer;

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
}

#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
use acacia_ecs::IncludeInactive;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::{GlobalTransform3D, LocalTransform3D};
use acacia_render3d::Camera3D;
use acacia_render3d::components::MeshFilter3D;

#[path = "surfaces/editor_2d.rs"]
mod editor_2d;
#[path = "surfaces/runtime_camera.rs"]
mod runtime_camera;

use super::ViewportRenderer;

impl ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(super) fn has_2d_editor_surface(&self) -> bool {
        let mut has_sprite = false;
        self.app
            .world
            .for_each_instance::<acacia_render2d::SpriteRenderer>(IncludeInactive, |_, _| {
                has_sprite = true
            });
        self.has_authored_camera2d()
            || has_sprite
            || self.has_tilemap_surface()
            || self.has_terrain2d_surface()
            || self.has_world_space_canvas2d()
    }

    #[cfg(feature = "editor-package-acacia-terrain2d")]
    fn has_terrain2d_surface(&self) -> bool {
        let mut found = false;
        self.app
            .world
            .for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(IncludeInactive, |_, _| {
                found = true
            });
        found
    }

    #[cfg(all(
        feature = "editor-package-acacia-rendering2d",
        not(feature = "editor-package-acacia-terrain2d")
    ))]
    fn has_terrain2d_surface(&self) -> bool {
        false
    }

    #[cfg(feature = "editor-package-acacia-tilemap")]
    fn has_tilemap_surface(&self) -> bool {
        let mut found = false;
        self.app
            .world
            .for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, _| found = true);
        found
    }

    #[cfg(all(
        feature = "editor-package-acacia-rendering2d",
        not(feature = "editor-package-acacia-tilemap")
    ))]
    fn has_tilemap_surface(&self) -> bool {
        false
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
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
                || self
                    .app
                    .world
                    .get_component::<MeshFilter3D>(entity)
                    .is_some()
                || self.app.world.get_component::<Camera3D>(entity).is_some()
        }) || self.has_world_space_canvas3d()
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn has_world_space_canvas2d(&self) -> bool {
        let mut found = false;
        self.app
            .world
            .for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_, canvas| {
                found |= canvas.mode == acacia_ui::RenderMode::WorldSpace
                    && self.canvas_has_2d_world_placement(canvas);
            });
        found
    }

    #[cfg(not(feature = "editor-package-acacia-ui"))]
    fn has_world_space_canvas2d(&self) -> bool {
        false
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn has_world_space_canvas3d(&self) -> bool {
        let mut found = false;
        self.app
            .world
            .for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_, canvas| {
                found |= canvas.mode == acacia_ui::RenderMode::WorldSpace
                    && self.canvas_has_3d_world_placement(canvas);
            });
        found
    }

    #[cfg(not(feature = "editor-package-acacia-ui"))]
    fn has_world_space_canvas3d(&self) -> bool {
        false
    }

    #[cfg(all(
        feature = "editor-package-acacia-rendering2d",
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
        not(feature = "editor-package-acacia-rendering2d"),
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
        feature = "editor-package-acacia-rendering2d",
        feature = "editor-package-acacia-ui"
    ))]
    pub(super) fn canvas_world_placement_transform_2d(
        &self,
        canvas: &acacia_ui::UICanvas,
    ) -> Option<acacia_ecs::Borrow<'_, GlobalTransform2D>> {
        let placement = canvas.world_placement?;
        self.app.world.get_component::<GlobalTransform2D>(placement)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn canvas_world_placement_transform_3d(
        &self,
        canvas: &acacia_ui::UICanvas,
    ) -> Option<acacia_ecs::Borrow<'_, GlobalTransform3D>> {
        let placement = canvas.world_placement?;
        self.app.world.get_component::<GlobalTransform3D>(placement)
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn has_authored_camera2d(&self) -> bool {
        let mut found = false;
        self.app
            .world
            .for_each_instance::<acacia_render2d::Camera2D>(IncludeInactive, |entity, _| {
                found |= entity != self.editor_camera_2d;
            });
        found
    }
}

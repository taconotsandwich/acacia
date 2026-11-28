#[path = "surfaces/editor_2d.rs"]
mod editor_2d;
#[path = "surfaces/runtime_camera.rs"]
mod runtime_camera;

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_ecs::IncludeInactive;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D};
use acacia_render3d::Camera3D;
use acacia_render3d::components::MeshFilter3D;

use super::ViewportRenderer;
use acacia_editor_host::viewport_contract::world_space_canvases;

impl ViewportRenderer {
    #[doc(hidden)]
    $test_visibility fn has_2d_editor_surface(&self) -> bool {
        self.view_2d
            .as_ref()
            .is_some_and(|view| view.has_surface(&self.app.world))
            || self.extensions.iter().any(|extension| extension.has_2d_surface(&self.app.world))
    }

    #[doc(hidden)]
    $test_visibility fn has_3d_editor_surface(&self) -> bool {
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

    #[doc(hidden)]
    $test_visibility fn has_world_space_canvas3d(&self) -> bool {
        world_space_canvases(&self.app.world, IncludeInactive)
            .iter()
            .any(|canvas| self.canvas_has_3d_world_placement(canvas.placement))
    }

    #[doc(hidden)]
    $test_visibility fn canvas_has_3d_world_placement(&self, placement: Option<Entity>) -> bool {
        let Some(placement) = placement else {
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

    #[doc(hidden)]
    $test_visibility fn canvas_world_placement_transform_3d(
        &self,
        placement: Option<Entity>,
    ) -> Option<acacia_ecs::Borrow<'_, GlobalTransform3D>> {
        let placement = placement?;
        self.app.world.get_component::<GlobalTransform3D>(placement)
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, World};
use acacia_render::camera::{CameraRenderType, CurrentRenderCamera};

use crate::camera3d::Camera3D;

struct MainCameraSelector3D<T> {
    selected: Option<(Entity, Camera3D, T)>,
}

impl<T> MainCameraSelector3D<T> {
    fn consider(&mut self, entity: Entity, camera: &Camera3D, value: T) {
        if camera.render_type != CameraRenderType::Base {
            return;
        }
        let wins = self.selected.as_ref().is_none_or(|(best_entity, best, _)| {
            camera
                .priority
                .cmp(&best.priority)
                .then_with(|| best_entity.index().cmp(&entity.index()))
                .is_gt()
        });
        if wins {
            self.selected = Some((entity, camera.clone(), value));
        }
    }
}

/// Select the main `Camera3D` from candidates the caller gathered under the
/// `Active` policy: the highest-priority enabled `Base` camera. Equal
/// priority prefers the lower runtime entity index, independent of archetype
/// or query iteration order.
pub fn select_main_camera3d<T>(
    candidates: impl IntoIterator<Item = (Entity, Camera3D, T)>,
) -> Option<(Entity, Camera3D, T)> {
    let mut selector = MainCameraSelector3D { selected: None };
    for (entity, camera, value) in candidates {
        selector.consider(entity, &camera, value);
    }
    selector.selected
}

/// Select the main `Camera3D` with a `GlobalTransform3D` that is active in
/// the hierarchy, by the [`select_main_camera3d`] rule.
pub fn main_camera3d(world: &World) -> Option<(Entity, Camera3D, GlobalTransform3D)> {
    let mut selector = MainCameraSelector3D { selected: None };
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), Active, ()>(
        |(entity, camera, transform)| selector.consider(entity, camera, *transform),
    );
    selector.selected
}

/// Select the camera the render pipeline is drawing. Falls back to
/// [`main_camera3d`] when no camera is being drawn or the recorded one is no
/// longer an enabled `Camera3D` active in the hierarchy.
pub fn render_camera3d(world: &World) -> Option<(Entity, Camera3D, GlobalTransform3D)> {
    let current = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|current| current.entity)
        .filter(|&entity| {
            world.is_active_in_hierarchy(entity)
                && world.is_component_enabled::<Camera3D>(entity)
                && world.is_component_enabled::<GlobalTransform3D>(entity)
        })
        .and_then(|entity| {
            let camera = world.get_component::<Camera3D>(entity)?;
            let transform = world.get_component::<GlobalTransform3D>(entity)?;
            Some((entity, camera.clone(), *transform))
        });
    current.or_else(|| main_camera3d(world))
}

#[cfg(test)]
#[path = "tests/camera_selection3d/mod.rs"]
mod tests;

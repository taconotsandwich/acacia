use std::cmp::Ordering;

use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, IncludeInactive, World};

use crate::camera2d::Camera2D;

/// Compare enabled `Camera2D` candidates by the active-camera rule.
///
/// Higher priority wins. Equal priority prefers the lower runtime entity
/// index, independent of archetype or query iteration order.
pub(crate) fn compare_camera2d_candidates(
    left_entity: Entity,
    left_camera: &Camera2D,
    right_entity: Entity,
    right_camera: &Camera2D,
) -> Ordering {
    left_camera
        .priority
        .cmp(&right_camera.priority)
        .then_with(|| right_entity.index().cmp(&left_entity.index()))
}

struct CameraSelector2D<T> {
    selected: Option<(Entity, Camera2D, T)>,
}

impl<T> CameraSelector2D<T> {
    fn consider(&mut self, entity: Entity, camera: Camera2D, value: T) {
        if !camera.enabled {
            return;
        }
        if self
            .selected
            .as_ref()
            .is_none_or(|(best_entity, best_camera, _)| {
                compare_camera2d_candidates(entity, &camera, *best_entity, best_camera).is_gt()
            })
        {
            self.selected = Some((entity, camera, value));
        }
    }

    fn finish(self) -> Option<(Entity, Camera2D, T)> {
        self.selected
    }
}

/// Select the active enabled `Camera2D` from arbitrary candidate data.
///
/// This is the common selection operation for consumers that already have
/// camera candidates available through a query or another world abstraction.
pub fn select_active_camera2d<T>(
    candidates: impl IntoIterator<Item = (Entity, Camera2D, T)>,
) -> Option<(Entity, Camera2D, T)> {
    let mut selector = CameraSelector2D { selected: None };
    for (entity, camera, value) in candidates {
        selector.consider(entity, camera, value);
    }
    selector.finish()
}

/// Select the active enabled `Camera2D`, without requiring a transform.
pub fn active_camera2d(world: &World) -> Option<(Entity, Camera2D)> {
    let mut selector = CameraSelector2D { selected: None };
    world.query_each::<(Entity, &Camera2D), IncludeInactive, ()>(|(_, (entity, camera))| {
        selector.consider(entity, *camera, ());
    });
    selector
        .finish()
        .map(|(entity, camera, ())| (entity, camera))
}

/// Select the active enabled `Camera2D` that has a `GlobalTransform2D`.
pub fn active_camera2d_with_transform(
    world: &World,
) -> Option<(Entity, Camera2D, GlobalTransform2D)> {
    let mut selector = CameraSelector2D { selected: None };
    world.query_each::<(Entity, &Camera2D, &GlobalTransform2D), IncludeInactive, ()>(
        |(_, (entity, camera, transform))| selector.consider(entity, *camera, *transform),
    );
    selector.finish()
}

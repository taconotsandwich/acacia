use std::cmp::Ordering;

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D, World};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{
    scene_referred_scale, CameraSourceKind, CurrentRenderCamera, CurrentRenderView,
    InterleavedCameraJobs, RenderViewSpace,
};
use glam::Mat4;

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
    world.query_each::<(Entity, &Camera2D), Active, ()>(|(entity, camera)| {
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
    world.query_each::<(Entity, &Camera2D, &GlobalTransform2D), Active, ()>(
        |(entity, camera, transform)| selector.consider(entity, *camera, *transform),
    );
    selector.finish()
}

/// A `Camera2D` with the transform it renders from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderCamera2D {
    pub entity: Entity,
    pub camera: Camera2D,
    pub transform: GlobalTransform2D,
}

/// The active `Camera2D`, which draws last and owns the window's view.
pub fn active_render_camera2d(world: &World) -> Option<RenderCamera2D> {
    active_camera2d_with_transform(world).map(|(entity, camera, transform)| RenderCamera2D {
        entity,
        camera,
        transform,
    })
}

/// The `Camera2D` the driver is rendering a job for, if the current job is one.
pub(crate) fn current_camera2d_job(world: &World) -> Option<RenderCamera2D> {
    let current = world.get_resource::<CurrentRenderCamera>()?;
    if current.kind != Some(CameraSourceKind::Camera2D) {
        return None;
    }
    camera2d_job(world, current.entity?)
}

/// `entity` as a `Camera2D` job, if it is an active camera with a transform.
pub(crate) fn camera2d_job(world: &World, entity: Entity) -> Option<RenderCamera2D> {
    let row = world.query_one::<(&Camera2D, &GlobalTransform2D), Active, ()>(entity)?;
    let (camera, transform) = row.get();
    Some(RenderCamera2D {
        entity,
        camera: *camera,
        transform: *transform,
    })
}

/// The view the 2D layer draws from in an output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Render2DView {
    /// A `Camera2D`'s, in its screen.
    Camera2D(RenderCamera2D),
    /// A 3D camera's, which sees the sprites on its layers in its world at
    /// z = 0.
    World3D {
        culling_mask: u32,
        view_projection: Mat4,
        /// Carries the sprites' authored colours into the camera's
        /// scene-referred light, where its tone map's exposure returns them.
        color_scale: f32,
    },
}

/// The view the 2D layer draws from in the output being rendered: a
/// `Camera2D` job's own. Unless each `Camera2D` renders its own job in this
/// frame, every other output draws the active `Camera2D`'s layer. Otherwise,
/// or with no active `Camera2D`, a 3D camera's output draws the sprites it
/// sees in its world.
pub fn render2d_view(world: &World) -> Option<Render2DView> {
    let current = world.get_resource::<CurrentRenderCamera>().map(|c| *c);
    let kind = current.and_then(|current| current.kind);
    if kind == Some(CameraSourceKind::Camera2D) {
        return current_camera2d_job(world).map(Render2DView::Camera2D);
    }
    if world.get_resource::<InterleavedCameraJobs>().is_none() {
        if let Some(camera) = active_render_camera2d(world) {
            return Some(Render2DView::Camera2D(camera));
        }
    }
    let current = current.filter(|_| kind == Some(CameraSourceKind::Camera3D))?;
    let view = world.get_resource::<CurrentRenderView>()?;
    let exposure_multiplier = world
        .get_resource::<CurrentRenderCameraOutput>()
        .map_or(1.0, |output| output.exposure_multiplier);
    (view.space == RenderViewSpace::World3D).then(|| Render2DView::World3D {
        culling_mask: current.culling_mask,
        view_projection: view.view_projection,
        color_scale: scene_referred_scale(exposure_multiplier),
    })
}

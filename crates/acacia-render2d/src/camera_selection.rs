use acacia_core::engine::EntityBits;
use std::cmp::Ordering;

use acacia_core::Entity;
use acacia_ecs::{Active, Resource, World, WorldTransform2D};
use acacia_render::{CameraRenderers, CameraSourceKind, CurrentRenderCamera, CurrentRenderView, RenderViewSpace};
use glam::Mat4;

use crate::camera2d::Camera2D;

/// Names the one `Camera2D` a world renders from, such as a tool's own view
/// camera. While it is present no other `Camera2D` renders or is the active
/// camera, whatever its enable state, so that state stays the authored one.
/// When the named camera is not an enabled `Camera2D` active in the
/// hierarchy, no `Camera2D` renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExclusiveCamera2D(pub Entity);

impl Resource for ExclusiveCamera2D {}

impl ExclusiveCamera2D {
    /// The exclusive camera `world` renders from, if it names one.
    pub fn of(world: &World) -> Option<Self> {
        world.get_resource::<Self>().map(|exclusive| *exclusive)
    }

    /// Whether `camera` may render while `exclusive`, if any, is in force.
    pub fn admits(exclusive: Option<&Self>, camera: Entity) -> bool {
        exclusive.is_none_or(|exclusive| exclusive.0 == camera)
    }
}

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
        if self.selected.as_ref().is_none_or(|(best_entity, best_camera, _)| {
            compare_camera2d_candidates(entity, &camera, *best_entity, best_camera).is_gt()
        }) {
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
pub fn select_active_camera_2d<T>(
    candidates: impl IntoIterator<Item = (Entity, Camera2D, T)>,
) -> Option<(Entity, Camera2D, T)> {
    let mut selector = CameraSelector2D { selected: None };
    for (entity, camera, value) in candidates {
        selector.consider(entity, camera, value);
    }
    selector.finish()
}

/// Select the active enabled `Camera2D` an [`ExclusiveCamera2D`] admits,
/// without requiring a transform.
pub fn active_camera_2d(world: &World) -> Option<(Entity, Camera2D)> {
    let exclusive = ExclusiveCamera2D::of(world);
    let mut selector = CameraSelector2D { selected: None };
    world.query_each::<(Entity, &Camera2D), Active, ()>(|(entity, camera)| {
        if ExclusiveCamera2D::admits(exclusive.as_ref(), entity)
            && acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready()
        {
            selector.consider(entity, *camera, ());
        }
    });
    selector.finish().map(|(entity, camera, ())| (entity, camera))
}

fn select_world_camera_2d<T>(
    world: &World,
    frame_only: bool,
    mut value_of: impl FnMut(Entity, &WorldTransform2D) -> T,
) -> Option<(Entity, Camera2D, T)> {
    let exclusive = ExclusiveCamera2D::of(world);
    let mut selector = CameraSelector2D { selected: None };
    world.query_each::<(Entity, &Camera2D, &WorldTransform2D), Active, ()>(|(entity, camera, transform)| {
        let target = acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture());
        let target_ok = if frame_only {
            target == acacia_render::render_texture_asset::CameraTargetTexture::Frame
        } else {
            target.is_ready()
        };
        if ExclusiveCamera2D::admits(exclusive.as_ref(), entity) && target_ok {
            selector.consider(entity, *camera, value_of(entity, transform));
        }
    });
    selector.finish()
}

/// Select the active enabled `Camera2D` that has a `WorldTransform2D`,
/// among the cameras an [`ExclusiveCamera2D`] admits.
pub fn active_camera_2d_with_transform(world: &World) -> Option<(Entity, Camera2D, WorldTransform2D)> {
    let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
    let alpha = if any_previous {
        acacia_ecs::engine::world_interpolation_alpha(world)
    } else {
        1.0
    };
    select_world_camera_2d(world, false, |entity, transform| {
        if any_previous {
            acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
        } else {
            *transform
        }
    })
}

/// Winning `Camera2D` drawing into the window (excluding render-texture
/// targets), with its priority, for cross-kind window main camera selection.
pub(crate) fn window_main_camera_2d(world: &World) -> Option<(Entity, i32)> {
    select_world_camera_2d(world, true, |_, _| ()).map(|(entity, camera, ())| (entity, camera.priority))
}

/// A `Camera2D` with the transform it renders from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderCamera2D {
    pub entity: Entity,
    pub camera: Camera2D,
    pub transform: WorldTransform2D,
}

/// The active `Camera2D`, which draws last and owns the window's view.
pub fn active_render_camera_2d(world: &World) -> Option<RenderCamera2D> {
    active_camera_2d_with_transform(world).map(|(entity, camera, transform)| RenderCamera2D {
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

/// `entity` as a `Camera2D` job, if it is an active camera with a transform
/// that an [`ExclusiveCamera2D`] admits.
pub(crate) fn camera2d_job(world: &World, entity: Entity) -> Option<RenderCamera2D> {
    if !ExclusiveCamera2D::admits(ExclusiveCamera2D::of(world).as_ref(), entity) {
        return None;
    }
    let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
    let row = world.query_one::<(&Camera2D, &WorldTransform2D), Active, ()>(entity)?;
    let (camera, transform) = row.get();
    if !acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready() {
        return None;
    }
    let visual = if any_previous {
        let alpha = acacia_ecs::engine::world_interpolation_alpha(world);
        acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
    } else {
        *transform
    };
    Some(RenderCamera2D {
        entity,
        camera: *camera,
        transform: visual,
    })
}

/// The view the 2D layer draws from in an output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Render2DView {
    /// A `Camera2D`'s, in its screen.
    Camera2D(RenderCamera2D),
    /// A 3D camera's, which sees the sprites on its layers in its world at
    /// z = 0.
    World3D { culling_mask: u32, view_projection: Mat4 },
}

/// The view the 2D layer draws from in the output being rendered: a
/// `Camera2D` job's own. Unless each `Camera2D` renders its own job among the
/// `Camera3D`s of this frame, every other output draws the active
/// `Camera2D`'s layer. Otherwise, or with no active `Camera2D`, a 3D
/// camera's output draws the sprites it sees in its world.
pub fn render_2d_view(world: &World) -> Option<Render2DView> {
    let current = world.get_resource::<CurrentRenderCamera>().map(|c| *c);
    let kind = current.and_then(|current| current.kind);
    if kind == Some(CameraSourceKind::Camera2D) {
        return current_camera2d_job(world).map(Render2DView::Camera2D);
    }
    if !camera2d_jobs_among_camera3d(world)
        && let Some(camera) = active_render_camera_2d(world)
    {
        return Some(Render2DView::Camera2D(camera));
    }
    let current = current.filter(|_| kind == Some(CameraSourceKind::Camera3D))?;
    let view = world.get_resource::<CurrentRenderView>()?;
    (view.space == RenderViewSpace::World3D).then(|| Render2DView::World3D {
        culling_mask: current.culling_mask,
        view_projection: view.view_projection,
    })
}

/// Whether each `Camera2D` renders its own job among the `Camera3D` jobs of
/// the frame.
fn camera2d_jobs_among_camera3d(world: &World) -> bool {
    world.get_resource::<CameraRenderers>().is_some_and(|renderers| {
        renderers.kind_cameras(CameraSourceKind::Camera2D).is_some()
            && renderers.kind_cameras(CameraSourceKind::Camera3D).is_some()
    })
}

use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Matrix4x4};
use acacia_ecs::{Active, Resource, World, WorldTransform3D};
use acacia_render::camera::{CameraRenderType, CurrentRenderCamera, CurrentRenderCameraOutput, CurrentRenderView};

use crate::camera3d::Camera3D;

/// Names the one `Camera3D` a world renders from, such as a tool's own view
/// camera. While it is present no other `Camera3D` renders or is selected
/// as the main camera, whatever its enable state, so that state stays the
/// authored one. When the named camera is not an enabled `Camera3D` active
/// in the hierarchy, no `Camera3D` renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExclusiveCamera3D(pub Entity);

impl Resource for ExclusiveCamera3D {}

impl ExclusiveCamera3D {
    /// The exclusive camera `world` renders from, if it names one.
    pub fn of(world: &World) -> Option<Self> {
        world.get_resource::<Self>().map(|exclusive| *exclusive)
    }

    /// Whether `camera` may render while `exclusive`, if any, is in force.
    pub fn admits(exclusive: Option<&Self>, camera: Entity) -> bool {
        exclusive.is_none_or(|exclusive| exclusive.0 == camera)
    }
}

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
pub fn select_main_camera_3d<T>(
    candidates: impl IntoIterator<Item = (Entity, Camera3D, T)>,
) -> Option<(Entity, Camera3D, T)> {
    let mut selector = MainCameraSelector3D { selected: None };
    for (entity, camera, value) in candidates {
        selector.consider(entity, &camera, value);
    }
    selector.selected
}

fn main_camera_3d_filtered(world: &World, frame_only: bool) -> Option<(Entity, Camera3D, WorldTransform3D)> {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut selector = MainCameraSelector3D { selected: None };
    world.query_each::<(Entity, &Camera3D, &WorldTransform3D), Active, ()>(|(entity, camera, transform)| {
        let target = acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture());
        let target_ok = if frame_only {
            target == acacia_render::render_texture_asset::CameraTargetTexture::Frame
        } else {
            target.is_ready()
        };
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity) && target_ok {
            selector.consider(entity, camera, *transform);
        }
    });
    selector.selected
}

/// Select the main `Camera3D` with a `WorldTransform3D` that is active in
/// the hierarchy, by the [`select_main_camera_3d`] rule, among the cameras an
/// [`ExclusiveCamera3D`] admits.
pub fn main_camera_3d(world: &World) -> Option<(Entity, Camera3D, WorldTransform3D)> {
    main_camera_3d_filtered(world, false)
}

/// Winning `Base` `Camera3D` drawing into the window (excluding render-texture
/// targets), with its priority, for cross-kind window main camera selection.
pub(crate) fn window_main_camera_3d(world: &World) -> Option<(Entity, i32)> {
    main_camera_3d_filtered(world, true).map(|(entity, camera, _)| (entity, camera.priority))
}

/// A probe face's camera snapshot, scoped to one capture output. The entity's
/// authored components remain unchanged. The view and target must match exactly.
#[derive(Clone)]
pub struct CaptureCamera3D {
    pub entity: Entity,
    pub camera: Camera3D,
    pub transform: WorldTransform3D,
}

impl Resource for CaptureCamera3D {}

/// Select the camera the render pipeline is drawing. Falls back to
/// [`main_camera_3d`] when no camera is being drawn or the recorded one is no
/// longer an enabled `Camera3D` active in the hierarchy that an
/// [`ExclusiveCamera3D`] admits.
pub fn render_camera_3d(world: &World) -> Option<(Entity, Camera3D, WorldTransform3D)> {
    let capture = world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.capture);
    if capture {
        let current = world.get_resource::<CurrentRenderCamera>();
        if let Some(face) = world.get_resource::<CaptureCamera3D>() {
            let view = world.get_resource::<CurrentRenderView>()?;
            let current = current?;
            let expected = (face.camera.view_matrix(&face.transform) * face.camera.projection_matrix()).to_glam();
            let face_target =
                acacia_render::render_texture_asset::resolve_camera_target(world, face.camera.target_texture())
                    .handle_bits();
            return (current.kind == Some(acacia_render::CameraSourceKind::Camera3D)
                && current.entity == Some(face.entity)
                && view.entity == Some(face.entity)
                && current.target_texture == face_target
                && view.target_texture == current.target_texture
                && view.unjittered_view_projection == expected)
                .then(|| (face.entity, face.camera.clone(), face.transform));
        }
        // A probe entity without its scoped face must never borrow the primary
        // camera. Real authored-camera captures retain their normal selection.
        if current.is_some_and(|current| {
            current.kind == Some(acacia_render::CameraSourceKind::Camera3D)
                && current
                    .entity
                    .is_some_and(|entity| world.get_component::<Camera3D>(entity).is_none())
        }) {
            return None;
        }
    }
    let exclusive = ExclusiveCamera3D::of(world);
    let current = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|current| current.entity)
        .filter(|&entity| ExclusiveCamera3D::admits(exclusive.as_ref(), entity))
        .and_then(|entity| {
            let row = world.query_one::<(&Camera3D, &WorldTransform3D), Active, ()>(entity)?;
            let (camera, transform) = row.get();
            if !acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready() {
                return None;
            }
            Some((entity, camera.clone(), *transform))
        });
    current.or_else(|| main_camera_3d(world))
}

/// Active 3D view's unjittered frustum, or the canonical camera's when no output
/// view is active. A 2D output has no 3D frustum.
pub fn active_camera_frustum(world: &World) -> Option<acacia_core::Frustum> {
    if let Some(view) = world.get_resource::<CurrentRenderView>() {
        return (view.space == acacia_render::RenderViewSpace::World3D)
            .then(|| acacia_core::Frustum::from_view_proj(view.unjittered_view_projection.to_script()));
    }
    render_camera_3d(world).map(|(_, camera, transform)| camera.frustum(&transform))
}

/// Active [`render_camera_3d`] frustum together with its unjittered view-projection matrix.
pub fn render_camera_3d_frustum(world: &World) -> (acacia_core::Frustum, glam::Mat4) {
    render_camera_3d(world)
        .map(|(_, camera, transform)| {
            let view_proj = (camera.view_matrix(&transform) * camera.projection_matrix()).to_glam();
            (camera.frustum(&transform), view_proj)
        })
        .unwrap_or_else(|| {
            (
                acacia_core::Frustum::from_view_proj(Matrix4x4::IDENTITY),
                Matrix4x4::IDENTITY.to_glam(),
            )
        })
}

#[cfg(test)]
#[path = "tests/camera_selection3d/mod.rs"]
mod tests;

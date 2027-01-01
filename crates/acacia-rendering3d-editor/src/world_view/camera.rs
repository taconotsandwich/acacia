//! The editor camera's pose and projection, as `Camera3D` draws them.

use acacia_core::Rect;
use acacia_core::engine::{ToGlam, VIEW_2D_DEPTH};
use acacia_ecs::WorldTransform3D;
use acacia_editor_host::world_view::view3d::ViewPose;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use glam::{Mat4, Quat, Vec2, Vec3};

/// The near clip plane of a flat view: in front of it is nothing the view
/// draws, and a lens refuses a plane at the camera itself.
const FLAT_NEAR_CLIP: f32 = 1e-3;

/// The transform a `Camera3D` draws `pose` from and a camera framed as it:
/// its projection, and its field of view and clip planes over the default
/// optics.
pub fn camera_of(pose: ViewPose) -> (WorldTransform3D, Camera3D) {
    match pose {
        ViewPose::Perspective {
            transform,
            fov_y,
            aspect,
            near,
            far,
        } => {
            let lens = CameraLens::default()
                .with_field_of_view(fov_y)
                .with_near_clip(near)
                .with_far_clip(far);
            (transform, framed(ProjectionType::Perspective, aspect, None, lens))
        }
        ViewPose::Flat(rect) => orthographic_view_of(rect),
    }
}

/// A camera with this framing, every value of which the editor's own views
/// keep in the range a camera takes.
fn framed(projection_type: ProjectionType, aspect: f32, height: Option<f32>, lens: CameraLens) -> Camera3D {
    let camera = Camera3D::default()
        .with_projection_type(projection_type)
        .with_aspect(aspect)
        .and_then(|camera| camera.with_lens(lens));
    match height {
        Some(height) => camera.and_then(|camera| camera.with_orthographic_size(height)),
        None => camera,
    }
    .expect("an editor view frames a scene")
}

/// The view-projection of `camera` at `transform`.
pub fn view_projection(transform: &WorldTransform3D, camera: &Camera3D) -> Mat4 {
    (camera.view_matrix(transform) * camera.projection_matrix()).to_glam()
}

/// Frame `camera` as `framing` is, keeping its optics.
pub(super) fn aim(camera: &mut Camera3D, framing: &Camera3D) {
    camera.set_projection_type(framing.projection_type());
    camera
        .set_aspect(framing.aspect())
        .and_then(|()| camera.set_orthographic_size(framing.orthographic_size()))
        .and_then(|()| camera.set_lens(with_framing(camera.lens(), framing.lens())))
        .expect("the framing comes from a camera");
}

/// `lens`'s optics framed by `framing`'s field of view and clip planes.
pub(super) fn with_framing(lens: CameraLens, framing: CameraLens) -> CameraLens {
    lens.with_field_of_view(framing.field_of_view)
        .with_near_clip(framing.near_clip)
        .with_far_clip(framing.far_clip)
}

/// The pose and camera that draw the 3D world over `rect` of the z = 0
/// plane where the 2D view draws its layer: looking down -Z with +Y up, from
/// in front of everything within [`VIEW_2D_DEPTH`] of the plane.
pub fn orthographic_view_of(rect: Rect) -> (WorldTransform3D, Camera3D) {
    let center = (rect.min() + rect.max()) * 0.5;
    let size = (rect.max() - rect.min()).to_glam().max(Vec2::splat(1e-6));
    let transform = acacia_ecs::engine::world_transform_3d(
        center.to_glam().extend(VIEW_2D_DEPTH),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        Vec3::ONE,
    );
    let lens = CameraLens::default()
        .with_near_clip(FLAT_NEAR_CLIP)
        .with_far_clip(2.0 * VIEW_2D_DEPTH);
    let camera = framed(ProjectionType::Orthographic, size.x / size.y, Some(size.y), lens);
    (transform, camera)
}

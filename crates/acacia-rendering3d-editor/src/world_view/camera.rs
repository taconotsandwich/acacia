//! The editor camera's pose and projection, as `Camera3D` draws them.

use acacia_core::Rect;
use acacia_ecs::WorldTransform3D;
use acacia_editor_host::world_view::view3d::ViewPose;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use glam::{Mat4, Quat, Vec3};

/// How far in front of and behind the z = 0 plane the 2D view draws the 3D
/// world.
pub const EDITOR_2D_VIEW_DEPTH: f32 = 1000.0;

/// The transform, projection and lens framing a `Camera3D` draws `pose`
/// with. The lens carries the pose's field of view and clip planes over the
/// default optics.
pub fn camera_of(pose: ViewPose) -> (WorldTransform3D, ProjectionType, CameraLens) {
    match pose {
        ViewPose::Perspective {
            transform,
            fov_y,
            aspect,
            near,
            far,
        } => (
            transform,
            ProjectionType::Perspective { aspect },
            CameraLens {
                field_of_view: fov_y,
                near_clip: near,
                far_clip: far,
                ..CameraLens::default()
            },
        ),
        ViewPose::Flat(rect) => orthographic_view_of(rect),
    }
}

/// The view-projection of a camera at `transform` with `projection` and
/// `lens`, as `Camera3D` draws it.
pub fn view_projection(transform: &WorldTransform3D, projection: ProjectionType, lens: CameraLens) -> Mat4 {
    let camera = Camera3D::default().with_projection_type(projection).with_lens(lens);
    camera.projection_matrix() * camera.view_matrix(transform)
}

/// `lens`'s optics framed by `framing`'s field of view and clip planes.
pub(super) fn with_framing(lens: CameraLens, framing: CameraLens) -> CameraLens {
    CameraLens {
        field_of_view: framing.field_of_view,
        near_clip: framing.near_clip,
        far_clip: framing.far_clip,
        ..lens
    }
}

/// The pose and projection that draw the 3D world over `rect` of the z = 0
/// plane where the 2D view draws its layer: looking down -Z with +Y up, from
/// in front of everything within [`EDITOR_2D_VIEW_DEPTH`] of the plane.
pub fn orthographic_view_of(rect: Rect) -> (WorldTransform3D, ProjectionType, CameraLens) {
    let center = (rect.min() + rect.max()) * 0.5;
    let half = (rect.max() - rect.min()) * 0.5;
    let transform = acacia_ecs::engine::world_transform_3d(
        center.extend(EDITOR_2D_VIEW_DEPTH),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        Vec3::ONE,
    );
    let projection = ProjectionType::Orthographic {
        left: -half.x,
        right: half.x,
        bottom: -half.y,
        top: half.y,
    };
    let lens = CameraLens {
        near_clip: 0.0,
        far_clip: 2.0 * EDITOR_2D_VIEW_DEPTH,
        ..CameraLens::default()
    };
    (transform, projection, lens)
}

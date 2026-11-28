//! The editor camera's pose and projection, as `Camera3D` draws them.

use acacia_ecs::GlobalTransform3D;
use acacia_editor_host::world_view::view_2d::ViewBounds;
use acacia_editor_host::world_view::view_3d::ViewPose;
use acacia_render3d::{Camera3D, Projection};
use glam::{Mat4, Quat, Vec3};

/// How far in front of and behind the z = 0 plane the 2D view draws the 3D
/// world.
pub const EDITOR_2D_VIEW_DEPTH: f32 = 1000.0;

/// The transform and projection a `Camera3D` draws `pose` with.
pub fn camera_of(pose: ViewPose) -> (GlobalTransform3D, Projection) {
    match pose {
        ViewPose::Perspective {
            transform,
            fov_y,
            aspect,
            near,
            far,
        } => (
            transform,
            Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            },
        ),
        ViewPose::Flat(rect) => orthographic_view_of(rect),
    }
}

/// The view-projection of a camera at `transform` with `projection`, as
/// `Camera3D` draws it.
pub fn view_projection(transform: &GlobalTransform3D, projection: Projection) -> Mat4 {
    let camera = Camera3D {
        projection,
        ..Camera3D::default()
    };
    camera.projection_matrix() * camera.view_matrix(transform)
}

/// The pose and projection that draw the 3D world over `rect` of the z = 0
/// plane where the 2D view draws its layer: looking down -Z with +Y up, from
/// in front of everything within [`EDITOR_2D_VIEW_DEPTH`] of the plane.
pub fn orthographic_view_of(rect: ViewBounds) -> (GlobalTransform3D, Projection) {
    let center = (rect.min + rect.max) * 0.5;
    let half = (rect.max - rect.min) * 0.5;
    let transform = GlobalTransform3D {
        position: center.extend(EDITOR_2D_VIEW_DEPTH),
        // Exactly half a turn about +Y, which turns the camera's forward, +Z,
        // to -Z.
        rotation: Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        scale: Vec3::ONE,
    };
    let projection = Projection::Orthographic {
        left: -half.x,
        right: half.x,
        bottom: -half.y,
        top: half.y,
        near: 0.0,
        far: 2.0 * EDITOR_2D_VIEW_DEPTH,
    };
    (transform, projection)
}

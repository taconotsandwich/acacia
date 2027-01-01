use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Rect, Vector2, Vector3};
use glam::{Vec2, Vec3};

use super::GizmoCamera;

#[test]
fn flat_project_onto_axis_projects_cursor_relative_to_origin() {
    let flat = GizmoCamera::Flat {
        rect: Rect::from_min_max(Vector2::splat(-20.0), Vector2::splat(20.0)),
        width: 100,
        height: 100,
        scale_factor: 1.0,
    };
    let projected =
        flat.to_camera_view(None)
            .project_onto_axis(Vec2::new(25.0, 50.0), Vec3::new(10.0, 5.0, 0.0), Vec3::X);
    assert!(
        (projected - Vec3::new(-10.0, 5.0, 0.0)).length() < 1e-4,
        "{projected:?}"
    );
}

#[test]
fn gizmo_sizes_follow_the_window_scale_factor() {
    let flat = |scale_factor| GizmoCamera::Flat {
        rect: Rect::from_min_max(Vector2::splat(-20.0), Vector2::splat(20.0)),
        width: 100,
        height: 100,
        scale_factor,
    };
    assert_eq!(flat(2.0).to_camera_view(None).scale_factor, 2.0);
    assert_eq!(
        flat(2.0).screen_scale(Vec3::ZERO),
        2.0 * flat(1.0).screen_scale(Vec3::ZERO)
    );

    let perspective = GizmoCamera::Perspective {
        eye: [0.0, 4.0, 4.0],
        target: [0.0, 0.0, 0.0],
        fov: std::f64::consts::FRAC_PI_4,
        width: 100,
        height: 100,
        scale_factor: 1.5,
    };
    assert_eq!(perspective.to_camera_view(None).scale_factor, 1.5);
    assert_eq!(perspective.to_camera_view(Some(glam::Mat4::IDENTITY)).scale_factor, 1.5);
}

#[test]
fn pixel_grid_snap_lands_off_grid_2d_nodes_on_exact_one_over_ppu_boundaries() {
    use acacia_core::{GizmoTool, NodePose3D, TransformSpace};
    use acacia_gizmos::handles::TransformDrag;
    use acacia_gizmos::{GizmoSnapSpec, TransformGizmoPart};

    // View [-1, 1] x [-1, 1] across 200 x 200 px => 100 px per world unit.
    let flat = GizmoCamera::Flat {
        rect: Rect::from_min_max(Vector2::splat(-1.0), Vector2::splat(1.0)),
        width: 200,
        height: 200,
        scale_factor: 1.0,
    };
    let flat_view = flat.to_camera_view(None);
    let ppu = 16.0_f32;
    let step = 1.0 / ppu;
    let snap = GizmoSnapSpec {
        enabled: true,
        move_step: step,
        ..GizmoSnapSpec::default()
    };
    // Off-grid start at (0.03, 0.07): screen x = (0.03 + 1) * 100 = 103, y = (1 - 0.07) * 100 = 93.
    let start_pos = Vec3::new(0.03, 0.07, 0.0);
    let start = NodePose3D::new(start_pos.to_script(), Quaternion::IDENTITY, Vector3::ONE);

    let axis_drag = TransformDrag::begin(
        GizmoTool::Move,
        TransformGizmoPart::AxisX,
        TransformSpace::Global,
        snap,
        true,
        Vec2::new(103.0, 93.0),
        start,
        start_pos,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(start_pos));
    // Drag to screen x = 114 => world x = 0.14 => snaps to 2/16 = 0.125.
    let (moved_axis, _) = axis_drag.evaluate(Vec2::new(114.0, 93.0), &flat_view).unwrap();
    assert!(
        (moved_axis.position.x - 0.125).abs() < 1e-5,
        "{:?}",
        moved_axis.position
    );
    assert!((moved_axis.position.y - 0.07).abs() < 1e-5, "{:?}", moved_axis.position);

    let plane_drag = TransformDrag::begin(
        GizmoTool::Move,
        TransformGizmoPart::PlaneXY,
        TransformSpace::Global,
        snap,
        true,
        Vec2::new(103.0, 93.0),
        start,
        start_pos,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(start_pos));
    // Drag to screen (114, 80) => world (0.14, 0.20) => snaps to (2/16, 3/16) = (0.125, 0.1875).
    let (moved_plane, _) = plane_drag.evaluate(Vec2::new(114.0, 80.0), &flat_view).unwrap();
    assert!(
        (moved_plane.position.x - 0.125).abs() < 1e-5,
        "{:?}",
        moved_plane.position
    );
    assert!(
        (moved_plane.position.y - 0.1875).abs() < 1e-5,
        "{:?}",
        moved_plane.position
    );
}

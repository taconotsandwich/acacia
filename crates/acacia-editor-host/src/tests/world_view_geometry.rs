use super::*;

#[test]
fn tool_shape_wireframe_emits_line_segment_endpoints() {
    let mut segments = Vec::new();
    let shape = ToolShape::Line {
        from: [1.0, 2.0, 3.0],
        to: [4.0, 5.0, 6.0],
        color: [1.0; 4],
        depth_mode: acacia_editor_protocol::viewport::GizmoDepthMode::DepthTested,
    };
    tool_shape_wireframe(&shape, &mut |a, b| segments.push((a, b)));
    assert_eq!(segments, vec![(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0))]);
}

#[test]
fn wire_rect_runs_counter_clockwise_from_the_lower_left_corner_in_the_turned_plane() {
    let edges = |corners: [Vec3; 4]| {
        (0..4)
            .map(|index| (corners[index], corners[(index + 1) % 4]))
            .collect::<Vec<_>>()
    };

    let mut segments = Vec::new();
    wire_rect(
        Vec3::new(1.0, 2.0, 3.0),
        Quat::IDENTITY,
        Vec2::new(4.0, 2.0),
        &mut |a, b| segments.push((a, b)),
    );
    assert_eq!(
        segments,
        edges([
            Vec3::new(-1.0, 1.0, 3.0),
            Vec3::new(3.0, 1.0, 3.0),
            Vec3::new(3.0, 3.0, 3.0),
            Vec3::new(-1.0, 3.0, 3.0),
        ])
    );

    // A quarter turn about +X lays the rectangle's local +Y along world +Z.
    let mut turned = Vec::new();
    wire_rect(
        Vec3::ZERO,
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        Vec2::new(4.0, 2.0),
        &mut |a, b| turned.push((a, b)),
    );
    let expected = edges([
        Vec3::new(-2.0, 0.0, -1.0),
        Vec3::new(2.0, 0.0, -1.0),
        Vec3::new(2.0, 0.0, 1.0),
        Vec3::new(-2.0, 0.0, 1.0),
    ]);
    assert_eq!(turned.len(), expected.len());
    for ((from, to), (expected_from, expected_to)) in turned.iter().zip(&expected) {
        assert!(from.abs_diff_eq(*expected_from, 1.0e-6), "{turned:?}");
        assert!(to.abs_diff_eq(*expected_to, 1.0e-6), "{turned:?}");
    }
}

#[test]
fn screen_axes_point_right_and_up_on_screen_in_perspective_and_flat_views() {
    // An eye at +Z looking down -Z with +Y up: screen right is world +X.
    let view = glam::camera::rh::view::look_at_mat4(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO, Vec3::Y);
    let perspective = glam::camera::rh::proj::directx::perspective(1.0, 1.5, 0.1, 100.0) * view;
    let (right, up) = screen_axes(perspective, Vec3::new(2.0, -1.0, 0.0)).expect("in front of the eye");
    assert!(right.abs_diff_eq(Vec3::X, 1.0e-3), "{right:?}");
    assert!(up.abs_diff_eq(Vec3::Y, 1.0e-3), "{up:?}");

    let flat = glam::camera::rh::proj::directx::orthographic(-4.0, 4.0, -3.0, 3.0, 0.1, 100.0) * view;
    let (right, up) = screen_axes(flat, Vec3::new(1.0, 1.0, -5.0)).expect("inside the view");
    assert!(right.abs_diff_eq(Vec3::X, 1.0e-3), "{right:?}");
    assert!(up.abs_diff_eq(Vec3::Y, 1.0e-3), "{up:?}");

    assert_eq!(
        screen_axes(perspective, Vec3::new(0.0, 0.0, 20.0)),
        None,
        "behind the eye"
    );
    assert_eq!(screen_axes(Mat4::ZERO, Vec3::ZERO), None, "a projection with no depth");
    assert_eq!(
        screen_axes(Mat4::from_scale(Vec3::new(0.0, 1.0, 1.0)), Vec3::ZERO),
        None,
        "a projection that flattens the screen's x"
    );
}

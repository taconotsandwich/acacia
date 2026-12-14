use super::*;

const EPSILON: f32 = 2.0e-4;
const CAMERA_POSITION: [f64; 3] = [4.0, 3.0, 6.0];
const CAMERA_TARGET: [f64; 3] = [0.0, 0.0, 0.0];
const CAMERA_FOV_Y: f64 = std::f64::consts::FRAC_PI_3;
const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

fn assert_f32_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < EPSILON, "expected {expected}, got {actual}");
}

fn assert_f64_near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < f64::from(EPSILON),
        "expected {expected}, got {actual}"
    );
}

fn assert_vec3_near(actual: Vec3, expected: Vec3) {
    assert!(
        actual.abs_diff_eq(expected, EPSILON),
        "expected {expected:?}, got {actual:?}"
    );
}

fn test_view_projection() -> Mat4 {
    let eye = Vec3::from_array([
        CAMERA_POSITION[0] as f32,
        CAMERA_POSITION[1] as f32,
        CAMERA_POSITION[2] as f32,
    ]);
    let target = Vec3::from_array([
        CAMERA_TARGET[0] as f32,
        CAMERA_TARGET[1] as f32,
        CAMERA_TARGET[2] as f32,
    ]);
    let view = look_at_mat4(eye, target, Vec3::Y);
    let projection = perspective(CAMERA_FOV_Y as f32, WIDTH as f32 / HEIGHT as f32, 0.1, 1000.0);
    projection * view
}

#[test]
fn tool_and_axis_string_mappings_are_closed() {
    assert_eq!(gizmo_tool_from_str("rotate"), GizmoTool::Rotate);
    assert_eq!(gizmo_tool_from_str("scale"), GizmoTool::Scale);
    assert_eq!(gizmo_tool_from_str("move"), GizmoTool::Move);
    assert_eq!(gizmo_tool_from_str("ROTATE"), GizmoTool::Move);
    assert_eq!(gizmo_tool_from_str("unknown"), GizmoTool::Move);

    for (input, expected) in [
        ("x", GizmoAxis::X),
        ("X", GizmoAxis::X),
        ("y", GizmoAxis::Y),
        ("Y", GizmoAxis::Y),
        ("z", GizmoAxis::Z),
        ("Z", GizmoAxis::Z),
        ("none", GizmoAxis::None),
        ("unknown", GizmoAxis::None),
    ] {
        assert_eq!(GizmoAxis::from_str(input), expected);
        assert_eq!(GizmoAxis::from_str(expected.as_str()), expected);
    }
}

#[test]
fn screen_scale_tracks_distance_and_enforces_its_minimum() {
    assert_f32_near(gizmo_screen_scale(Vec3::ZERO, Vec3::ZERO), 0.1);
    assert_f32_near(gizmo_screen_scale(Vec3::new(0.0, 0.0, 0.5), Vec3::ZERO), 0.1);
    assert_f32_near(gizmo_screen_scale(Vec3::new(0.0, 0.0, 2.0), Vec3::ZERO), 0.3);
    assert_f32_near(gizmo_screen_scale(Vec3::new(0.0, 3.0, 4.0), Vec3::ZERO), 0.75);
}

#[test]
fn distance_scaled_handles_keep_the_same_projected_length() {
    let width = 800;
    let height = 600;
    let eye = Vec3::ZERO;
    let view = look_at_mat4(eye, -Vec3::Z, Vec3::Y);
    let projection = perspective(std::f32::consts::FRAC_PI_3, width as f32 / height as f32, 0.1, 1000.0);
    let view_projection = projection * view;

    let projected_lengths: Vec<f64> = [5.0_f32, 20.0]
        .into_iter()
        .map(|distance| {
            let origin = Vec3::new(0.0, 0.0, -distance);
            let tip = origin + Vec3::X * gizmo_screen_scale(origin, eye);
            let origin_screen = world_to_screen(origin, &view_projection, width, height).expect("visible origin");
            let tip_screen = world_to_screen(tip, &view_projection, width, height).expect("visible tip");
            (tip_screen.0 - origin_screen.0).hypot(tip_screen.1 - origin_screen.1)
        })
        .collect();

    assert_f64_near(projected_lengths[0], projected_lengths[1]);
}

#[test]
fn world_to_screen_projects_known_points_and_rejects_points_behind_camera() {
    let eye = Vec3::new(0.0, 0.0, 10.0);
    let view = look_at_mat4(eye, Vec3::ZERO, Vec3::Y);
    let projection = perspective(std::f32::consts::FRAC_PI_2, 2.0, 0.1, 1000.0);
    let view_projection = projection * view;

    let center = world_to_screen(Vec3::ZERO, &view_projection, 200, 100).expect("origin is visible");
    assert_f64_near(center.0, 100.0);
    assert_f64_near(center.1, 50.0);

    let upper_right = world_to_screen(Vec3::new(10.0, 5.0, 0.0), &view_projection, 200, 100).expect("point is visible");
    assert_f64_near(upper_right.0, 150.0);
    assert_f64_near(upper_right.1, 25.0);

    assert_eq!(
        world_to_screen(Vec3::new(0.0, 0.0, 11.0), &view_projection, 200, 100),
        None
    );
}

#[test]
fn point_to_segment_distance_clamps_to_endpoints_and_handles_zero_length() {
    assert_f64_near(point_to_segment_dist(5.0, 3.0, 0.0, 0.0, 10.0, 0.0), 3.0);
    assert_f64_near(point_to_segment_dist(13.0, 4.0, 0.0, 0.0, 10.0, 0.0), 5.0);
    assert_f64_near(point_to_segment_dist(4.0, 5.0, 1.0, 1.0, 1.0, 1.0), 5.0);
}

#[test]
fn center_mouse_ray_starts_on_near_plane_and_points_at_target() {
    let (origin, direction) = unproject_mouse_ray(
        400.0,
        300.0,
        800,
        600,
        [0.0, 0.0, 10.0],
        [0.0, 0.0, 0.0],
        std::f64::consts::FRAC_PI_2,
    );

    assert_vec3_near(origin, Vec3::new(0.0, 0.0, 9.9));
    assert_vec3_near(direction, -Vec3::Z);
}

#[test]
fn public_projection_maps_mouse_to_axis_and_plane() {
    let camera_position = [0.0, 0.0, 10.0];
    let camera_target = [0.0, 0.0, 0.0];
    let fov = std::f64::consts::FRAC_PI_2;

    let on_axis = project_mouse_onto_axis(
        600.0,
        300.0,
        800,
        600,
        camera_position,
        camera_target,
        fov,
        Vec3::ZERO,
        Vec3::X,
    );
    assert_vec3_near(on_axis, Vec3::new(20.0 / 3.0, 0.0, 0.0));

    let on_plane = project_mouse_onto_plane(
        600.0,
        300.0,
        800,
        600,
        camera_position,
        camera_target,
        fov,
        Vec3::ZERO,
        Vec3::Z,
    )
    .expect("the ray intersects the XY plane");
    assert_vec3_near(on_plane, Vec3::new(20.0 / 3.0, 0.0, 0.0));

    assert_eq!(
        project_mouse_onto_plane(
            400.0,
            300.0,
            800,
            600,
            camera_position,
            camera_target,
            fov,
            Vec3::ZERO,
            Vec3::X,
        ),
        None
    );
}

#[test]
fn linear_gizmo_hit_test_selects_every_axis_for_move_and_scale() {
    let entity_position = Vec3::ZERO;
    let eye = Vec3::new(
        CAMERA_POSITION[0] as f32,
        CAMERA_POSITION[1] as f32,
        CAMERA_POSITION[2] as f32,
    );
    let scale = gizmo_screen_scale(entity_position, eye);
    let view_projection = test_view_projection();

    for tool in [GizmoTool::Move, GizmoTool::Scale] {
        for (direction, expected_axis) in [
            (Vec3::X, GizmoAxis::X),
            (Vec3::Y, GizmoAxis::Y),
            (Vec3::Z, GizmoAxis::Z),
        ] {
            let handle_point = entity_position + direction * scale * 0.85;
            let click = world_to_screen(handle_point, &view_projection, WIDTH, HEIGHT).expect("handle is visible");

            assert_eq!(
                gizmo_hit_test(
                    entity_position,
                    CAMERA_POSITION,
                    CAMERA_TARGET,
                    CAMERA_FOV_Y,
                    click.0,
                    click.1,
                    WIDTH,
                    HEIGHT,
                    tool,
                ),
                expected_axis
            );
        }
    }

    assert_eq!(
        gizmo_hit_test(
            entity_position,
            CAMERA_POSITION,
            CAMERA_TARGET,
            CAMERA_FOV_Y,
            10.0,
            10.0,
            WIDTH,
            HEIGHT,
            GizmoTool::Move,
        ),
        GizmoAxis::None
    );
}

#[test]
fn rotate_gizmo_hit_test_selects_each_colored_ring() {
    let entity_position = Vec3::ZERO;
    let eye = Vec3::new(
        CAMERA_POSITION[0] as f32,
        CAMERA_POSITION[1] as f32,
        CAMERA_POSITION[2] as f32,
    );
    let scale = gizmo_screen_scale(entity_position, eye);
    let view_projection = test_view_projection();
    let rings = [
        (Vec3::Y, Vec3::Z, GizmoAxis::X),
        (Vec3::Z, Vec3::X, GizmoAxis::Y),
        (Vec3::X, Vec3::Y, GizmoAxis::Z),
    ];

    for (u_axis, v_axis, expected_axis) in rings {
        let ring_point = entity_position + (u_axis + v_axis).normalize() * scale;
        let click = world_to_screen(ring_point, &view_projection, WIDTH, HEIGHT).expect("ring is visible");

        assert_eq!(
            gizmo_hit_test(
                entity_position,
                CAMERA_POSITION,
                CAMERA_TARGET,
                CAMERA_FOV_Y,
                click.0,
                click.1,
                WIDTH,
                HEIGHT,
                GizmoTool::Rotate,
            ),
            expected_axis
        );
    }
}

#[test]
fn hit_test_rejects_gizmo_geometry_behind_camera() {
    let entity_position = Vec3::new(0.0, 0.0, 20.0);
    let camera_position = [0.0, 0.0, 10.0];
    let camera_target = [0.0, 0.0, 0.0];

    for tool in [GizmoTool::Move, GizmoTool::Rotate, GizmoTool::Scale] {
        assert_eq!(
            gizmo_hit_test(
                entity_position,
                camera_position,
                camera_target,
                std::f64::consts::FRAC_PI_2,
                400.0,
                300.0,
                800,
                600,
                tool,
            ),
            GizmoAxis::None
        );
    }
}

#[test]
fn rotate_gizmo_hit_test_uses_offset_ring_endpoints_for_nonzero_entity_pos() {
    let entity_position = Vec3::new(1.5, -1.0, 0.5);
    let eye = Vec3::new(
        CAMERA_POSITION[0] as f32,
        CAMERA_POSITION[1] as f32,
        CAMERA_POSITION[2] as f32,
    );
    let scale = gizmo_screen_scale(entity_position, eye);
    let view_projection = test_view_projection();
    let angle = 2.0 * std::f32::consts::PI * 1.5 / 48.0;
    let ring_point = entity_position + (Vec3::Y * angle.cos() + Vec3::Z * angle.sin()) * scale;
    let click = world_to_screen(ring_point, &view_projection, WIDTH, HEIGHT).expect("ring point is visible");

    assert_eq!(
        gizmo_hit_test(
            entity_position,
            CAMERA_POSITION,
            CAMERA_TARGET,
            CAMERA_FOV_Y,
            click.0,
            click.1,
            WIDTH,
            HEIGHT,
            GizmoTool::Rotate,
        ),
        GizmoAxis::X
    );
}

#[test]
fn rotate_gizmo_hit_test_hits_midpoint_between_ring_samples() {
    let entity_position = Vec3::ZERO;
    let camera_position = [0.0, 0.0, 10.0];
    let camera_target = [0.0, 0.0, 0.0];
    let fov_y = 0.3_f64;
    let size = 1200_u32;
    let eye = Vec3::new(0.0, 0.0, 10.0);
    let view = look_at_mat4(eye, Vec3::ZERO, Vec3::Y);
    let proj = perspective(fov_y as f32, 1.0, 0.1, 1000.0);
    let vp = proj * view;

    let scale = gizmo_screen_scale(entity_position, eye);
    let angle = 2.0 * std::f32::consts::PI * 24.5 / 48.0;
    let ring_point = Vec3::new(angle.cos(), angle.sin(), 0.0) * scale;
    let click = world_to_screen(ring_point, &vp, size, size).expect("ring midpoint is visible");

    assert_eq!(
        gizmo_hit_test(
            entity_position,
            camera_position,
            camera_target,
            fov_y,
            click.0,
            click.1,
            size,
            size,
            GizmoTool::Rotate,
        ),
        GizmoAxis::Z
    );
}

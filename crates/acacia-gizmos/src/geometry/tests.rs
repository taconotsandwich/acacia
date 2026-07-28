use super::*;

const FLOATS_PER_LINE: usize = 14;
const POSITION_EPSILON: f32 = 1.0e-5;

#[derive(Clone, Copy, Debug)]
struct GizmoLine {
    start: Vec3,
    start_color: [f32; 4],
    end: Vec3,
    end_color: [f32; 4],
}

fn decode_lines(vertices: &[f32]) -> Vec<GizmoLine> {
    assert_eq!(
        vertices.len() % FLOATS_PER_LINE,
        0,
        "a line stream must contain complete pairs of position/color vertices"
    );

    vertices
        .chunks_exact(FLOATS_PER_LINE)
        .map(|line| GizmoLine {
            start: Vec3::new(line[0], line[1], line[2]),
            start_color: [line[3], line[4], line[5], line[6]],
            end: Vec3::new(line[7], line[8], line[9]),
            end_color: [line[10], line[11], line[12], line[13]],
        })
        .collect()
}

fn assert_vec3_near(actual: Vec3, expected: Vec3) {
    assert!(
        actual.abs_diff_eq(expected, POSITION_EPSILON),
        "expected {expected:?}, got {actual:?}"
    );
}

fn assert_line(line: GizmoLine, start: Vec3, end: Vec3, color: [f32; 4]) {
    assert_vec3_near(line.start, start);
    assert_vec3_near(line.end, end);
    assert_eq!(line.start_color, color);
    assert_eq!(line.end_color, color);
}

#[test]
fn push_gizmo_line_serializes_two_colored_vertices() {
    let mut vertices = Vec::new();
    let start = Vec3::new(-1.5, 2.0, 3.25);
    let end = Vec3::new(4.0, -5.5, 6.0);
    let color = [0.1, 0.2, 0.3, 0.4];

    push_gizmo_line(&mut vertices, start, end, color);

    assert_eq!(
        vertices,
        vec![-1.5, 2.0, 3.25, 0.1, 0.2, 0.3, 0.4, 4.0, -5.5, 6.0, 0.1, 0.2, 0.3, 0.4,]
    );
}

#[test]
fn move_gizmo_has_three_colored_axes_and_four_arrowhead_edges_each() {
    let origin = Vec3::new(2.0, -3.0, 4.0);
    let scale = 10.0;
    let mut vertices = Vec::new();

    build_move_gizmo(&mut vertices, origin, scale);

    let lines = decode_lines(&vertices);
    assert_eq!(lines.len(), 15);

    let axes = [
        (Vec3::X, Vec3::Z, -Vec3::Y, GIZMO_COLOR_X),
        (Vec3::Y, -Vec3::Z, -Vec3::X, GIZMO_COLOR_Y),
        (Vec3::Z, -Vec3::X, -Vec3::Y, GIZMO_COLOR_Z),
    ];
    for (axis_index, (direction, perpendicular_1, perpendicular_2, color)) in
        axes.into_iter().enumerate()
    {
        let first = axis_index * 5;
        let tip = origin + direction * scale;
        let arrow_base = tip - direction * 1.5;

        assert_line(lines[first], origin, tip, color);
        assert_line(
            lines[first + 1],
            tip,
            arrow_base + perpendicular_1 * 0.6,
            color,
        );
        assert_line(
            lines[first + 2],
            tip,
            arrow_base - perpendicular_1 * 0.6,
            color,
        );
        assert_line(
            lines[first + 3],
            tip,
            arrow_base + perpendicular_2 * 0.6,
            color,
        );
        assert_line(
            lines[first + 4],
            tip,
            arrow_base - perpendicular_2 * 0.6,
            color,
        );
    }
}

#[test]
fn rotate_gizmo_builds_three_closed_colored_48_segment_rings() {
    let origin = Vec3::new(-2.0, 3.0, 5.0);
    let scale = 2.5;
    let mut vertices = Vec::new();

    build_rotate_gizmo(&mut vertices, origin, scale);

    let lines = decode_lines(&vertices);
    assert_eq!(lines.len(), 3 * 48);

    let rings = [
        (Vec3::Y, Vec3::Z, GIZMO_COLOR_X),
        (Vec3::Z, Vec3::X, GIZMO_COLOR_Y),
        (Vec3::X, Vec3::Y, GIZMO_COLOR_Z),
    ];
    for (ring_index, (u_axis, v_axis, color)) in rings.into_iter().enumerate() {
        for segment in 0..48 {
            let angle_0 = std::f32::consts::TAU * segment as f32 / 48.0;
            let angle_1 = std::f32::consts::TAU * (segment + 1) as f32 / 48.0;
            let expected_start = origin + (u_axis * angle_0.cos() + v_axis * angle_0.sin()) * scale;
            let expected_end = origin + (u_axis * angle_1.cos() + v_axis * angle_1.sin()) * scale;

            assert_line(
                lines[ring_index * 48 + segment],
                expected_start,
                expected_end,
                color,
            );
        }

        let first = lines[ring_index * 48];
        let last = lines[ring_index * 48 + 47];
        assert_vec3_near(last.end, first.start);
    }
}

#[test]
fn scale_gizmo_has_three_colored_axes_and_twelve_edge_endpoint_cubes() {
    let origin = Vec3::new(1.0, 2.0, -4.0);
    let scale = 2.0;
    let mut vertices = Vec::new();

    build_scale_gizmo(&mut vertices, origin, scale);

    let lines = decode_lines(&vertices);
    assert_eq!(lines.len(), 3 * 13);

    let axes = [
        (Vec3::X, Vec3::Z, -Vec3::Y, GIZMO_COLOR_X),
        (Vec3::Y, -Vec3::Z, -Vec3::X, GIZMO_COLOR_Y),
        (Vec3::Z, -Vec3::X, -Vec3::Y, GIZMO_COLOR_Z),
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (axis_index, (direction, perpendicular_1, perpendicular_2, color)) in
        axes.into_iter().enumerate()
    {
        let first = axis_index * 13;
        let tip = origin + direction * scale;
        let along_axis = direction * 0.1;
        let across_1 = perpendicular_1 * 0.1;
        let across_2 = perpendicular_2 * 0.1;
        let corners = [
            tip - along_axis - across_1 - across_2,
            tip + along_axis - across_1 - across_2,
            tip + along_axis + across_1 - across_2,
            tip - along_axis + across_1 - across_2,
            tip - along_axis - across_1 + across_2,
            tip + along_axis - across_1 + across_2,
            tip + along_axis + across_1 + across_2,
            tip - along_axis + across_1 + across_2,
        ];

        assert_line(lines[first], origin, tip, color);
        for (edge_index, (start, end)) in edges.into_iter().enumerate() {
            assert_line(
                lines[first + edge_index + 1],
                corners[start],
                corners[end],
                color,
            );
        }
    }
}

#[test]
fn build_gizmo_vertices_dispatches_tool_with_distance_scaled_geometry() {
    let entity_position = Vec3::new(1.0, -2.0, 3.0);
    let camera_position = entity_position + Vec3::Z * 20.0;

    for tool in [GizmoTool::Move, GizmoTool::Rotate, GizmoTool::Scale] {
        let mut expected = Vec::new();
        match tool {
            GizmoTool::Move => build_move_gizmo(&mut expected, entity_position, 3.0),
            GizmoTool::Rotate => build_rotate_gizmo(&mut expected, entity_position, 3.0),
            GizmoTool::Scale => build_scale_gizmo(&mut expected, entity_position, 3.0),
        }

        assert_eq!(
            build_gizmo_vertices(entity_position, camera_position, tool),
            expected
        );
    }
}

#[test]
fn perpendiculars_form_the_expected_orthonormal_basis() {
    let axis_cases = [
        (Vec3::X, Vec3::Z, -Vec3::Y),
        (Vec3::Y, -Vec3::Z, -Vec3::X),
        (Vec3::Z, -Vec3::X, -Vec3::Y),
    ];
    for (direction, expected_1, expected_2) in axis_cases {
        let (perpendicular_1, perpendicular_2) = perpendiculars(direction);
        assert_vec3_near(perpendicular_1, expected_1);
        assert_vec3_near(perpendicular_2, expected_2);
    }

    let direction = Vec3::new(2.0, -3.0, 5.0).normalize();
    let (perpendicular_1, perpendicular_2) = perpendiculars(direction);
    assert!((perpendicular_1.length() - 1.0).abs() < POSITION_EPSILON);
    assert!((perpendicular_2.length() - 1.0).abs() < POSITION_EPSILON);
    assert!(direction.dot(perpendicular_1).abs() < POSITION_EPSILON);
    assert!(direction.dot(perpendicular_2).abs() < POSITION_EPSILON);
    assert!(perpendicular_1.dot(perpendicular_2).abs() < POSITION_EPSILON);
    assert_vec3_near(direction.cross(perpendicular_1), perpendicular_2);
}

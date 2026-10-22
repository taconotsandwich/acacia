//! The shapes gizmo drawers send, as the segments and points the Viewport
//! draws.

use super::*;
use serde_json::json;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn drawn(shape: serde_json::Value) -> GizmoFrame {
    let shape: GizmoShape = serde_json::from_value(shape).expect("a shape drawers send");
    let mut frame = GizmoFrame::default();
    push_shape(&mut frame, &shape);
    frame
}

fn ends(frame: &GizmoFrame) -> impl Iterator<Item = Vec3> + '_ {
    frame
        .lines
        .iter()
        .flat_map(|line| [Vec3::from_array(line.from), Vec3::from_array(line.to)])
}

#[test]
fn a_wire_disc_is_a_closed_circle_facing_its_normal() {
    let frame = drawn(json!({
        "kind": "wireDisc", "center": [1.0, 2.0, 3.0], "normal": [0.0, 0.0, 2.0],
        "radius": 0.5, "color": RED,
    }));
    assert_eq!(frame.lines.len(), gizmo_geometry::CIRCLE_SEGMENTS);
    for end in ends(&frame) {
        assert!((end.z - 3.0).abs() < 1e-5, "{end} leaves the disc's plane");
        assert!((end.distance(Vec3::new(1.0, 2.0, 3.0)) - 0.5).abs() < 1e-5);
    }
    let (first, last) = (frame.lines[0], frame.lines[frame.lines.len() - 1]);
    assert!(Vec3::from_array(first.from).distance(Vec3::from_array(last.to)) < 1e-5);
    assert!(frame.lines.iter().all(|line| line.rgba == [255, 0, 0, 255]));

    let flat = drawn(json!({
        "kind": "wireDisc", "center": [0.0, 0.0, 0.0], "normal": [0.0, 0.0, 0.0],
        "radius": 1.0, "color": RED,
    }));
    assert!(flat.lines.is_empty(), "a disc with no normal draws nothing");
}

#[test]
fn a_wire_rect_lies_in_its_rotations_xy_plane() {
    // A quarter turn about Y carries local X to world -Z and keeps Y.
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let frame = drawn(json!({
        "kind": "wireRect", "center": [0.0, 0.0, 0.0], "rotation": rotation.to_array(),
        "size": [2.0, 1.0], "color": RED,
    }));
    assert_eq!(frame.lines.len(), 4);
    for end in ends(&frame) {
        assert!(end.x.abs() < 1e-5, "{end} leaves the rect's plane");
        assert!(
            (end.z.abs() - 1.0).abs() < 1e-5,
            "{end} is not half the width out"
        );
        assert!(
            (end.y.abs() - 0.5).abs() < 1e-5,
            "{end} is not half the height out"
        );
    }
}

#[test]
fn a_wire_box_turns_with_its_rotation_and_a_wire_cube_does_not() {
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
    let turned = drawn(json!({
        "kind": "wireBox", "center": [0.0, 0.0, 0.0], "rotation": rotation.to_array(),
        "size": [2.0, 2.0, 2.0], "color": RED,
    }));
    assert_eq!(turned.lines.len(), 12);
    for end in ends(&turned) {
        assert!((end.y.abs() - 1.0).abs() < 1e-5);
        assert!(
            end.x.abs() < 1e-5 || end.z.abs() < 1e-5,
            "{end} is not on a turned corner"
        );
        assert!((end.x.hypot(end.z) - std::f32::consts::SQRT_2).abs() < 1e-5);
    }

    let cube = drawn(json!({
        "kind": "wireCube", "center": [0.0, 0.0, 0.0], "size": [2.0, 2.0, 2.0],
        "color": RED,
    }));
    assert_eq!(cube.lines.len(), 12);
    assert!(ends(&cube).all(|end| end.abs().abs_diff_eq(Vec3::ONE, 1e-6)));
}

#[test]
fn a_point_is_drawn_as_a_point_not_as_segments() {
    let frame = drawn(json!({"kind": "point", "position": [1.0, 2.0, 3.0], "color": RED}));
    assert!(frame.lines.is_empty());
    assert_eq!(
        frame.points,
        [GizmoPoint {
            position: [1.0, 2.0, 3.0],
            rgba: [255, 0, 0, 255],
        }]
    );
}

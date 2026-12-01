use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3};

use super::{at, fields, handle};
use crate::spatial::{emitter::EMITTER, fields::Fields, geometry::Pose, gizmo, handle::FieldValue};

fn positions(points: &[[f32; 3]]) -> Fields {
    let items = points
        .iter()
        .map(|value| PropertyValue::vec3(Vec3::from_array(*value)))
        .collect();
    fields([("Positions", PropertyValue::Array { items })])
}

#[test]
fn each_position_draws_from_the_node_and_offers_a_handle() {
    let pose = at(Vec3::X);
    let fields = positions(&[[0.0, 2.0, 0.0], [0.0, 0.0, 3.0]]);
    let gizmo = gizmo::of(EMITTER, &fields, pose).unwrap();

    assert_eq!(gizmo.shapes.len(), 2);
    assert!(
        gizmo
            .shapes
            .iter()
            .all(|shape| matches!(shape, ToolShape::Line { from, .. } if *from == Vec3::X.to_array()))
    );
    assert!(matches!(gizmo.shapes[0], ToolShape::Line { to, .. } if to == [1.0, 2.0, 0.0]));
    assert!(matches!(gizmo.shapes[1], ToolShape::Line { to, .. } if to == [1.0, 0.0, 3.0]));
    assert_eq!(handle(&gizmo, "Positions[1]").at, Vec3::new(1.0, 0.0, 3.0));
}

#[test]
fn positions_turn_with_the_node_and_a_drag_gives_them_back_in_its_space() {
    let pose = Pose {
        position: Vec3::X,
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    };
    let gizmo = gizmo::of(EMITTER, &positions(&[[0.0, 0.0, 2.0]]), pose).unwrap();
    let handle = handle(&gizmo, "Positions[0]");
    assert!(handle.at.distance(Vec3::new(3.0, 0.0, 0.0)) < 1e-5);

    let ray = super::ray_through(handle.at + Vec3::Y);
    let Some(FieldValue::Vector(local)) = handle.value(ray) else {
        panic!("a point drag gives a vector");
    };
    assert!(local.distance(Vec3::new(0.0, 1.0, 2.0)) < 1e-5, "{local}");
}

#[test]
fn an_emitter_with_no_list_offers_nothing_to_drag() {
    let gizmo = gizmo::of(EMITTER, &Fields::default(), at(Vec3::X)).unwrap();
    assert!(gizmo.handles.is_empty());
    assert!(gizmo.shapes.is_empty());
}

#[test]
fn a_preview_moves_the_one_position_being_dragged() {
    let fields = positions(&[[0.0, 2.0, 0.0], [0.0, 0.0, 3.0]])
        .with("Positions[1]", FieldValue::Vector(Vec3::new(5.0, 0.0, 0.0)));
    assert_eq!(
        fields.vectors("Positions"),
        [Vec3::new(0.0, 2.0, 0.0), Vec3::new(5.0, 0.0, 0.0)]
    );

    let beyond = fields.with("Positions[9]", FieldValue::Vector(Vec3::ONE));
    assert_eq!(beyond.vectors("Positions").len(), 2);
}

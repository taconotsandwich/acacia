//! The gizmo drawers of the host's gizmo test, for nodes that carry the
//! `game::Turret` script. Each draw logs to `calls.txt`.

use acacia_editor_rs::{EditorContext, EditorGizmos, GizmoTarget, GizmoType, draw_gizmo, json};

use crate::record::record;

struct Turret;

#[draw_gizmo(Turret, selected, component_id = "game::Turret")]
fn draw_aim(target: GizmoTarget<Turret>, kind: GizmoType) {
    assert!(kind.contains(GizmoType::SELECTED));
    let position = target.position();
    let range = target.get::<f32>("range").unwrap();
    EditorGizmos::draw_line(
        position,
        [position[0] + range, position[1], position[2]],
        Some([1.0, 0.0, 0.0, 1.0]),
    )
    .unwrap();
    record("gizmo.aim");
}

#[draw_gizmo(Turret, selected, component_id = "game::Turret")]
fn draw_broken(target: GizmoTarget<Turret>, _: GizmoType) {
    EditorGizmos::draw_wire_cube(target.position(), [1.0; 3], None).unwrap();
    panic!("broken fixture gizmo");
}

#[draw_gizmo(Turret, selected, not_selected, component_id = "game::Turret")]
fn draw_cube(target: GizmoTarget<Turret>, _: GizmoType) {
    let editor = EditorContext::current().unwrap();
    assert!(
        editor
            .invoke("Acacia.Editor.Session.Selection.Nodes", json!({}))
            .is_err()
    );
    EditorGizmos::draw_wire_cube(target.position(), [target.get("range").unwrap(), 1.0, 1.0], None).unwrap();
    record("gizmo.cube");
}

#[draw_gizmo(Turret, not_selected, component_id = "game::Turret")]
fn draw_sphere(target: GizmoTarget<Turret>, kind: GizmoType) {
    assert!(kind.contains(GizmoType::NOT_SELECTED));
    EditorGizmos::draw_wire_sphere(target.position(), target.get("range").unwrap(), None).unwrap();
    record("gizmo.sphere");
}

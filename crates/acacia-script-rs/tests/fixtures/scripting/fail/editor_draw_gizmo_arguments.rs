use acacia_script_rs::script::editor::draw_gizmo;
use acacia_script_host::{editor::GizmoTarget, editor::GizmoType};

struct Turret;

#[draw_gizmo(Turret)]
fn no_state(_target: GizmoTarget<Turret>, _state: GizmoType) {}

#[draw_gizmo(Turret, hovered)]
fn unknown_state(_target: GizmoTarget<Turret>, _state: GizmoType) {}

#[draw_gizmo(Turret, selected)]
fn returns_a_value(_target: GizmoTarget<Turret>, _state: GizmoType) -> u32 {
    0
}

fn main() {}

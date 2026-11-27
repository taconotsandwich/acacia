use super::*;

/// Register a selectable world node at `pos` with the given node id.
pub fn node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(pos));
    renderer.entity_to_node.insert(entity, id.to_string());
    entity
}

pub fn identity_transform() -> TransformValues {
    TransformValues {
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    }
}

#[test]
fn gizmo_drag_math_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("../../viewport/gizmo.rs");
    let drag_src = include_str!("../../viewport/gizmo_drag.rs");

    for token in [
        "project_mouse_onto_axis",
        "project_mouse_onto_plane",
        "fn angle_in_plane",
    ] {
        assert!(drag_src.contains(token), "gizmo_drag must own `{token}`");
        assert!(
            !gizmo_src.contains(token),
            "renderer gizmo module must not own `{token}`"
        );
    }
    assert!(
        gizmo_src.contains("GizmoDrag::begin"),
        "renderer gizmo module should delegate drag creation"
    );
}

#[cfg(feature = "rendering2d")]
#[test]
fn gizmo_2d_drawing_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("../../viewport/gizmo.rs");
    let gizmo_2d_src = include_str!("../../viewport/gizmo_2d.rs");

    assert!(
        !gizmo_src.contains("$test_visibility fn draw_2d_gizmo("),
        "renderer gizmo module must not own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("$test_visibility fn draw_2d_gizmo("),
        "2D gizmo module must own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("EDITOR_GIZMO_2D_X"),
        "2D gizmo module must own 2D overlay colors"
    );
}

#[cfg(feature = "rendering2d")]
#[test]
fn picking2d_geometry_is_split_from_picker_orchestration() {
    let picking_src = include_str!("../../../../acacia-editor-host/src/viewport/picking2d.rs");
    let geometry_src =
        include_str!("../../../../acacia-editor-host/src/viewport/picking2d_geometry.rs");

    assert!(
        !picking_src.contains("pub(super) fn world_to_cell("),
        "2D picker orchestration must not own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn world_to_cell("),
        "2D picking geometry module must own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn sprite_world_hit("),
        "2D picking geometry module must own sprite hit-test geometry"
    );
}

use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};

#[test]
fn a_2d_camera_is_marked_with_the_camera_icon() {
    crate::initialize_editor_registry();
    let icons = acacia_editor_protocol::editor_registry().entries::<GizmoIconComponent>();
    let cameras: Vec<&str> = icons
        .iter()
        .filter(|icon| icon.kind == GizmoKind::Camera)
        .map(|icon| icon.component)
        .collect();
    assert_eq!(cameras, ["acacia.render2d.Camera2D"]);
}

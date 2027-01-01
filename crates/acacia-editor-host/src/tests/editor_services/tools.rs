use super::*;

#[test]
fn invalid_tool_shapes_are_dropped_and_reported_once_while_valid_shapes_pass() {
    let mut tool = ExtensionTool::default();
    let valid = ToolShape::Line {
        from: [0.0; 3],
        to: [1.0, 0.0, 0.0],
        color: [1.0; 4],
        depth_mode: acacia_editor_protocol::viewport::GizmoDepthMode::Overlay,
    };
    let invalid = ToolShape::ScreenSquare {
        at: [0.0; 3],
        pixels: -2.0,
        color: [1.0; 4],
    };
    let (kept, errors) = tool.accept_shapes("fixture.tool", vec![invalid.clone(), valid.clone()]);
    assert_eq!(kept, vec![valid.clone()]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("fixture.tool"));

    let (kept_again, errors_again) = tool.accept_shapes("fixture.tool", vec![invalid, valid.clone()]);
    assert_eq!(kept_again, vec![valid]);
    assert!(errors_again.is_empty(), "{errors_again:?}");
}

#[test]
fn universal_and_rect_activate_as_builtin_tools_without_extension_lookup() {
    use acacia_core::GizmoTool;
    use acacia_editor::session::EditorSession;
    use acacia_editor::state::ToolId;

    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    let services = crate::editor_services::fixture::services_for_session(session);
    for (id, expected_gizmo) in [("universal", GizmoTool::Universal), ("rect", GizmoTool::Rect)] {
        let result = services.activate_tool(id);
        assert!(result.is_success(), "{id}: {}", result.message);
        assert!(!services.sync_active_tool(), "{id} must not trigger extension sync");
        assert_eq!(services.session().borrow().active_tool().as_str(), id);
        assert!(services.active_extension_tool().0.is_none());
        let mut view = crate::test_support::world_view::TestWorldView::new(64, 64);
        crate::viewport_input::apply_active_tool(&mut view, &ToolId::new(id));
        assert!(view.gizmo_visible, "{id} must show gizmo");
        assert_eq!(view.gizmo_tool, expected_gizmo);
    }
    let errors: Vec<String> = services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level != acacia_editor::state::ConsoleLevel::Info)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected warning/error console entries: {errors:?}"
    );
    services.shutdown_with_host();
}

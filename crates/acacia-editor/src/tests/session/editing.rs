use super::*;

#[test]
fn session_edits_component_field_and_reports_inspector_refresh() {
    let (mut session, _) = audio_listener_session();

    let result = session.set_selected_node_component_field("AudioListener", "volume", "0.5");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let volume = session
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap()
        .value;
    assert_eq!(volume, "0.500");
}

#[test]
fn session_reports_failed_component_edit() {
    let (mut session, _) = audio_listener_session();

    let result = session.set_selected_node_component_field("AudioListener", "volume", "abc");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("Component edit blocked:"))
    );
}

#[test]
fn session_edits_transform_field_and_supports_undo() {
    let (mut session, _) = transform_session();

    let result = session.set_selected_node_transform_field("position", "1, 2, 3");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
    let position = session
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Position")
        .unwrap()
        .value;
    assert_eq!(position, "1.000, 2.000, 3.000");

    // The edit is undoable: rewinding restores the original transform.
    assert!(session.snapshot().can_undo);
    session.undo();
    let restored = session
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Position")
        .unwrap()
        .value;
    assert_eq!(restored, "0.000, 0.000, 0.000");
}

#[test]
fn session_reports_failed_transform_edit() {
    let (mut session, _) = transform_session();

    let result = session.set_selected_node_transform_field("scale", "1, nope, 3");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    // The invalid edit must not mutate the node.
    let scale = session
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Scale")
        .unwrap()
        .value;
    assert_eq!(scale, "1.000, 1.000, 1.000");
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("Transform edit blocked:"))
    );
}

#[test]
fn session_clear_selection_drops_active_node_and_refreshes() {
    let (mut session, node_id) = transform_session();
    assert_eq!(session.snapshot().selected_node_id, node_id);

    let result = session.clear_selection();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(session.snapshot().selected_node_id.is_empty());
    // The Escape shortcut routes through this, so it must repaint the world,
    // assets, and inspector surfaces that show the (now empty) selection.
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
}

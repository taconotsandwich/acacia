use super::*;

fn editor(id: &str, display_name: &str, priority: i64) -> InspectorEditorDescriptor {
    InspectorEditorDescriptor {
        id: id.to_string(),
        component_type: "LocalTransform3D".to_string(),
        display_name: display_name.to_string(),
        priority,
    }
}

#[test]
fn inspector_editor_registration_is_keyed_replacing_and_deterministic() {
    let mut session = EditorSession::new();
    session.register_inspector_editor(editor("z-last", "Old Last", 10));
    session.register_inspector_editor(editor("a-first", "First", 20));
    session.register_inspector_editor(editor("z-last", "New Last", 30));

    let editors = session.inspector_editors();
    assert_eq!(
        editors
            .iter()
            .map(|editor| editor.id.as_str())
            .collect::<Vec<_>>(),
        ["a-first", "z-last"]
    );
    assert_eq!(editors[1].display_name, "New Last");
    assert_eq!(editors[1].priority, 30);
}

#[test]
fn startup_inspector_reload_replaces_changes_and_removals_without_losing_explicit_editors() {
    let mut session = EditorSession::new();
    session.register_inspector_editor(editor("explicit", "Registered by API", 20));
    session.replace_startup_inspector_editors(vec![
        editor("changed", "Before rebuild", 10),
        editor("removed", "Removed by rebuild", 10),
        editor("explicit", "Plugin collision", 10),
    ]);
    let result = session.replace_startup_inspector_editors(vec![
        editor("changed", "After rebuild", 30),
        editor("added", "Added by rebuild", 40),
    ]);
    assert_eq!(result.refresh_hints, vec![EditorRefreshHint::Inspector]);
    assert_eq!(
        session.inspector_editors(),
        vec![
            editor("added", "Added by rebuild", 40),
            editor("changed", "After rebuild", 30),
            editor("explicit", "Registered by API", 20),
        ]
    );
    session.replace_startup_inspector_editors(Vec::new());
    assert_eq!(
        session.inspector_editors(),
        vec![editor("explicit", "Registered by API", 20)]
    );
}

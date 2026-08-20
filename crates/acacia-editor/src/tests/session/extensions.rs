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

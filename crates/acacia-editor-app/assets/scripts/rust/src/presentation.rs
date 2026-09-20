use acacia_editor::state::EditorPanelSnapshot;
use acacia_ui::script::UiPresentationCommands;
use acacia_ui_api::{
    UiBindingId, UiCollectionFieldId, UiCollectionFieldValue, UiCollectionId, UiDocumentInstanceId,
    UiValue,
};

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    error: &str,
) {
    for (name, value) in [
        ("project-name", snapshot.project_name.as_str()),
        ("selected-node", snapshot.selected_node_name.as_str()),
        ("status", snapshot.viewport_status.as_str()),
        ("error", error),
    ] {
        let value = commands.text_value(value);
        commands.set_binding(document, UiBindingId::from_name(name), value);
    }
    for (name, value) in [
        ("can-save", snapshot.can_save_world),
        ("can-undo", snapshot.can_undo),
        ("can-redo", snapshot.can_redo),
        ("has-error", !error.is_empty()),
    ] {
        commands.set_binding(
            document,
            UiBindingId::from_name(name),
            UiValue::boolean(value),
        );
    }
    let rows: Vec<_> = snapshot
        .nodes
        .iter()
        .map(|node| {
            let key = commands.text_key(&node.id);
            let name = commands.text_value(&node.name);
            commands.record(
                key,
                &[UiCollectionFieldValue {
                    field: UiCollectionFieldId::from_name("name"),
                    value: name,
                }],
            )
        })
        .collect();
    commands.replace_collection(document, UiCollectionId::from_name("nodes"), &rows);
}

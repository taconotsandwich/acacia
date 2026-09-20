use acacia_editor::{
    presentation::{play::play_chrome_state, preview::world_viewport_context},
    state::EditorPanelSnapshot,
};
use acacia_ui::script::UiPresentationCommands;
use acacia_ui_api::{UiBindingId, UiDocumentInstanceId, UiValue};

pub fn text(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    name: &str,
    text: &str,
) {
    let value = commands.text_value(text);
    commands.set_binding(document, UiBindingId::from_name(name), value);
}

pub fn flag(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    name: &str,
    value: bool,
) {
    commands.set_binding(
        document,
        UiBindingId::from_name(name),
        UiValue::boolean(value),
    );
}

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
) {
    let play = play_chrome_state(snapshot.play_session_state);
    let (label, detail, _, _) = world_viewport_context(snapshot);
    let context = if detail.is_empty() {
        label
    } else {
        format!("{label} | {detail}")
    };
    for (name, value) in [
        ("project-name", snapshot.project_name.as_str()),
        ("selected-node", snapshot.selected_node_name.as_str()),
        ("status-context", context.as_str()),
        ("status-play", if play.playing { play.label } else { "" }),
    ] {
        let value = commands.text_value(value);
        commands.set_binding(document, UiBindingId::from_name(name), value);
    }
    for (name, value) in [
        ("can-save", snapshot.can_save_world),
        ("can-undo", snapshot.can_undo),
        ("can-redo", snapshot.can_redo),
        ("can-play", snapshot.play_session_state.can_enter()),
        ("can-stop", snapshot.play_session_state.can_stop()),
        ("can-pause", play.can_pause),
    ] {
        commands.set_binding(
            document,
            UiBindingId::from_name(name),
            UiValue::boolean(value),
        );
    }
}

pub fn publish_workflow(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    workflow: &crate::workflow::EditorWorkflow,
) {
    for (name, value) in [
        ("rebuild-open", workflow.rebuild.is_some()),
        ("can-build", !workflow.is_building),
    ] {
        commands.set_binding(
            document,
            UiBindingId::from_name(name),
            UiValue::boolean(value),
        );
    }
    let (title, reason) = workflow
        .rebuild
        .as_ref()
        .map(|(title, reason)| (title.as_str(), reason.as_str()))
        .unwrap_or_default();
    for (name, text) in [("rebuild-title", title), ("rebuild-reason", reason)] {
        let value = commands.text_value(text);
        commands.set_binding(document, UiBindingId::from_name(name), value);
    }
}

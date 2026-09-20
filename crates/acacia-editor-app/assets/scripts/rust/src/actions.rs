use acacia_editor_protocol::{routes::api, EditorHostRequest, EditorHostValue};
use acacia_ui::script::{arena_slice, arena_str, UiActionEvent};
use acacia_ui_api::{UiActionId, UiActionSelection};

pub fn result(result: acacia_editor::session::EditorCommandResult) -> Result<(), String> {
    if result.is_success() {
        Ok(())
    } else {
        Err(result.message)
    }
}

pub fn request(action: UiActionId) -> Option<EditorHostRequest> {
    [
        ("save", api::EDITOR_APPLICATION_SAVE_CURRENT_WORLD),
        ("save-all", api::EDITOR_APPLICATION_SAVE_ALL),
        ("undo", api::UNDO_EDITOR_UNDO_UNDO),
        ("redo", api::UNDO_EDITOR_UNDO_REDO),
    ]
    .into_iter()
    .find(|(name, _)| action == UiActionId::from_name(name))
    .map(|(_, api)| EditorHostRequest::new(api))
}

pub fn select_nodes(event: &UiActionEvent, selection: UiActionSelection) -> EditorHostRequest {
    let nodes: Vec<_> = arena_slice(event.arena(), selection.selected_keys)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|key| arena_str(event.arena(), key.text))
        .map(|id| EditorHostValue::String(id.to_owned()))
        .collect();
    if nodes.is_empty() {
        EditorHostRequest::new(api::WORLD_SELECTION_CLEAR)
    } else {
        EditorHostRequest::new(api::WORLD_SELECTION_SET)
            .with_argument("nodes", EditorHostValue::List(nodes))
    }
}

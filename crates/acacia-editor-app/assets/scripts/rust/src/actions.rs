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

pub fn execute(
    action: UiActionId,
    session: &acacia_editor_host::session_thread::SessionHandle,
) -> Option<Result<(), String>> {
    if let Some(request) = request(action) {
        let response = session.dispatch(request);
        return Some(if response.is_success() {
            Ok(())
        } else {
            Err(response.message)
        });
    }
    if action == UiActionId::from_name("clear-recent") {
        return Some(
            session
                .with_session(|session| {
                    session
                        .clear_recent_projects()
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .unwrap_or_else(|| Err("The editor services are unavailable.".into())),
        );
    }
    if action == UiActionId::from_name("project-settings") {
        return Some(
            session
                .command(|session| session.select_project_settings())
                .map(result)
                .unwrap_or_else(|| Err("The editor services are unavailable.".into())),
        );
    }
    let duplicate = action == UiActionId::from_name("duplicate");
    if !duplicate && action != UiActionId::from_name("delete") {
        return None;
    }
    Some(
        session
            .command(move |session| {
                if duplicate {
                    session.duplicate_node_selection()
                } else {
                    session.delete_node_selection()
                }
            })
            .map(result)
            .unwrap_or_else(|| Err("The editor services are unavailable.".into())),
    )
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

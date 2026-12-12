use acacia_editor_protocol::{EditorHostRequest, routes::api};
use acacia_ui_api::UiActionId;

/// A command's outcome as a toast reports it: only a failure is an error. A
/// command that changed nothing did not fail, as the host routes answer it,
/// and a press on a timeline clip that moved nothing says so with no words.
pub fn result(result: acacia_editor::session::EditorCommandResult) -> Result<(), String> {
    use acacia_editor::session::EditorCommandStatus;
    match result.status {
        EditorCommandStatus::Failed => Err(result.message),
        EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => Ok(()),
    }
}

pub fn request(action: UiActionId) -> Option<EditorHostRequest> {
    [
        ("--save", api::EDITOR_APPLICATION_SAVE_CURRENT_WORLD),
        ("--undo", api::UNDO_EDITOR_UNDO_UNDO),
        ("--redo", api::UNDO_EDITOR_UNDO_REDO),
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
        // A failed command's words are in its error, not in its message.
        return Some(match session.dispatch(request).error {
            None => Ok(()),
            Some(error) => Err(error.message),
        });
    }
    if action == UiActionId::from_name("--clear-recent") {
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
    if action == UiActionId::from_name("--project-settings") {
        return Some(
            session
                .command(|session| session.select_project_settings())
                .map(result)
                .unwrap_or_else(|| Err("The editor services are unavailable.".into())),
        );
    }
    let duplicate = action == UiActionId::from_name("--duplicate");
    if !duplicate && action != UiActionId::from_name("--delete") {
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

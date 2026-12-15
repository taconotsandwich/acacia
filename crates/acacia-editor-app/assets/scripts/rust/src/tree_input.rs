//! The world hierarchy's own clicks and commands. Slint's shortcut scope and
//! Edit menu act on world nodes alone (`shortcut_scope.slint:87-97`): an asset
//! structure row takes no keys and no Edit command.

use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIActionId, UIActionPayloadData, UIEventId, UIEventPhase, UIPointerButton};
use acacia_ui_script::UIActionEvent;

/// A click below the hierarchy rows clears the world selection.
pub fn blank_click(
    event: &UIActionEvent,
    session: &SessionHandle,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    if event.what() != (UIEventId::Click, UIEventPhase::End)
        || event.authored_id() != "hierarchy-blank"
        || !matches!(event.payload(), Some(UIActionPayloadData::Pointer(pointer)) if pointer.button == UIPointerButton::Primary)
    {
        return None;
    }
    if session.read().snapshot.play_session_state.is_active() {
        return Some(Ok(()));
    }
    Some(crate::actions::result(
        session.command(|session| session.clear_selection())?,
    ))
}

/// Edit > Rename always renames the world node, as in Slint.
pub fn command(action: UIActionId, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    if action != UIActionId::from_name("--rename") {
        return None;
    }
    let snapshot = session.read().snapshot;
    if let [node] = snapshot.selected_node_ids.as_slice()
        && !snapshot.play_session_state.is_active()
    {
        let node = node.clone();
        session.with_session(move |session| session.begin_node_rename(&node))?;
    }
    Some(Ok(()))
}

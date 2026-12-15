//! The world hierarchy's own clicks and commands. Slint's shortcut scope and
//! Edit menu act on world nodes alone (`shortcut_scope.slint:87-97`): an asset
//! structure row takes no keys and no Edit command.

use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionId, UiActionPayloadData, UiEventId, UiEventPhase, UiPointerButton};
use acacia_ui_script::UiActionEvent;

/// A click below the hierarchy rows clears the world selection.
pub fn blank_click(
    event: &UiActionEvent,
    session: &SessionHandle,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    if event.what() != (UiEventId::Click, UiEventPhase::End)
        || event.authored_id() != "hierarchy-blank"
        || !matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Primary)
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
pub fn command(action: UiActionId, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    if action != UiActionId::from_name("--rename") {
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

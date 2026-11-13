//! The search above the settings target, which keeps the settings sections
//! and pages whose title, rows or keywords match what is typed.

use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase, UiPropertyId};

use crate::presentation::{flag, text};

const SEARCH: &str = "settings-search";

pub(super) fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
) {
    let search = &snapshot.presentation.inspector.settings_search;
    text(commands, document, SEARCH, search);
    let visible = snapshot.inspector_target_type == "project-settings";
    flag(commands, document, "settings-search-visible", visible);
}

/// The search filters as it is typed; Escape empties it and leaves it, as
/// the asset search does.
pub(super) fn handle(
    event: &UiActionEvent,
    session: &SessionHandle,
    clear_focus: &mut Option<u64>,
) -> Option<Result<(), String>> {
    if event.authored_id() != SEARCH {
        return None;
    }
    match event.what() {
        (UiEventId::Change, UiEventPhase::End) if event.changed() == Some(UiPropertyId::TEXT) => {
            let text = event.text()?.to_owned();
            session.with_session(move |session| {
                session.presentation_mut().inspector.settings_search = text
            })?;
        }
        (UiEventId::Submit, UiEventPhase::Cancel) => {
            session.with_session(|session| {
                session.presentation_mut().inspector.settings_search.clear()
            })?;
            *clear_focus = Some(event.window());
        }
        _ => return None,
    }
    Some(Ok(()))
}

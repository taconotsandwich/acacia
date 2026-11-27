use acacia_editor::{
    presentation::rename::{RenameKind, RenameSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiEventId, UiEventPhase, UiPropertyId};

use crate::{actions, elements::Elements};

#[derive(Clone, Default)]
pub struct Rename {
    active: Option<RenameSession>,
    draft: Option<String>,
    clear_focus: Option<u64>,
}

impl Rename {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if !matches!(
            event.authored_id(),
            "hierarchy-rename-input" | "structure-rename-input"
        ) {
            return None;
        }
        let edit = self.active.clone()?;
        let snapshot = session.read().snapshot;
        if current(&snapshot) != Some(&edit) || event.item_text_key() != Some(edit.target.as_str())
        {
            return Some(Ok(()));
        }
        match event.what() {
            (UiEventId::Change, UiEventPhase::End)
                if event.changed() == Some(UiPropertyId::TEXT) =>
            {
                self.draft = Some(event.text()?.to_owned());
            }
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End) => {
                // Enter takes the field down as Escape does, so it lets go of
                // the keyboard too; a blur has already moved focus on.
                if event.what() == (UiEventId::Submit, UiEventPhase::End) {
                    self.clear_focus = Some(event.window());
                }
                let text = self.draft.take().unwrap_or_else(|| edit.text.clone());
                return Some(actions::result(session.command(
                    move |session| match edit.kind {
                        RenameKind::Node => session.finish_node_rename(&edit.target, &text),
                        RenameKind::AssetElement => {
                            session.finish_asset_element_rename(&edit.document, &edit.target, &text)
                        }
                    },
                )?));
            }
            // Escape keeps the old name and lets go of the keyboard, as
            // Slint's FlatField does once the field closes.
            (UiEventId::Submit, UiEventPhase::Cancel) => {
                self.draft = None;
                self.clear_focus = Some(event.window());
                session
                    .with_session(move |session| session.cancel_rename(edit.kind, &edit.target))?;
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
    ) {
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
        let edit = current(snapshot);
        if self.active.as_ref() == edit {
            return;
        }
        self.draft = None;
        let Some(edit) = edit else {
            self.active = None;
            return;
        };
        let (tree, input) = match edit.kind {
            RenameKind::Node => ("hierarchy", "hierarchy-rename-input"),
            RenameKind::AssetElement => ("asset-structure", "structure-rename-input"),
        };
        let Some(tree) = elements.get(tree) else {
            return;
        };
        self.active = Some(edit.clone());
        let key = commands.text_key(&edit.target);
        commands.try_focus_collection_item(tree, key, input);
    }
}

fn current(snapshot: &EditorPanelSnapshot) -> Option<&RenameSession> {
    RenameSession::world(snapshot)
        .or_else(|| RenameSession::asset_element(snapshot, &snapshot.selected_asset_id))
}

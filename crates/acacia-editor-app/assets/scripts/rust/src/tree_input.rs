use acacia_editor::{
    presentation::asset_structure::AssetStructurePanel, state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionId, UiActionKind, UiActionPayloadData, UiElementId, UiPointerButton, UiPopupCloseReason,
};
use acacia_window::{WindowId, WindowInputFrames, WindowMenu, WindowMenuEntry};

#[derive(Clone, Copy, PartialEq)]
enum Tree {
    Hierarchy,
    Structure,
}

#[derive(Clone, Default)]
pub struct TreeInput {
    focus: Option<(Tree, UiElementId, u64)>,
    edit_target: Option<(String, String)>,
    popup_escaped: bool,
}

impl TreeInput {
    pub fn observe_event(&mut self, event: &UiActionEvent, session: &SessionHandle) -> bool {
        let previous = self.edit_target.clone();
        if let Some(UiActionPayloadData::PopupClosed(closed)) = event.payload() {
            self.popup_escaped |= closed.reason == UiPopupCloseReason::Escape;
        }
        if matches!(
            event.kind(),
            UiActionKind::PointerDown | UiActionKind::Focus
        ) && !matches!(event.authored_id(), "structure-row" | "asset-structure")
            && !event.authored_id().starts_with("menu-")
        {
            self.edit_target = None;
        }
        if event.kind() == UiActionKind::Focus
            || (event.kind() == UiActionKind::PointerDown
                && matches!(event.authored_id(), "hierarchy-row" | "structure-row"))
        {
            self.focus = match event.authored_id() {
                "hierarchy-row" => Some(Tree::Hierarchy),
                "structure-row" => Some(Tree::Structure),
                _ => None,
            }
            .map(|tree| (tree, event.source(), event.window()));
            if matches!(self.focus, Some((Tree::Structure, _, _))) {
                let snapshot = session.read().snapshot;
                self.edit_target = Some((
                    snapshot.project_path.clone(),
                    snapshot.selected_asset_id.clone(),
                ));
            }
        } else if matches!(event.kind(), UiActionKind::Blur | UiActionKind::Unmounted)
            && self
                .focus
                .is_some_and(|(_, element, _)| element == event.source())
        {
            self.focus = None;
        }
        previous != self.edit_target
    }

    pub fn blank_click(
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.kind() != UiActionKind::Click
            || !matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Primary)
        {
            return None;
        }
        let tree = match event.authored_id() {
            "hierarchy-blank" => Tree::Hierarchy,
            "asset-structure" => Tree::Structure,
            _ => return None,
        };
        Self::edit(tree, "clear-selection", session)
    }

    pub fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        window: Option<WindowId>,
        text_focused: bool,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let popup_escaped = std::mem::take(&mut self.popup_escaped);
        // Slint's shortcut scope sees a bare Escape before anything focused
        // does and clears the world selection, unless a text field holds
        // focus, the game plays, or the Escape just closed a popup.
        let escape = window
            .and_then(|window| frames.get(window))
            .is_some_and(|frame| {
                frame.focused()
                    && !frame.focus_lost()
                    && frame.key_transitions().iter().any(|key| {
                        key.pressed
                            && key.control_path == "Keyboard/Escape"
                            && !key.modifiers.control
                            && !key.modifiers.meta
                            && !key.modifiers.alt
                            && !key.modifiers.shift
                    })
            });
        if escape && !popup_escaped && !text_focused {
            let model = session.read().snapshot;
            if !model.selected_node_ids.is_empty() && !model.play_session_state.is_active() {
                return Self::edit(Tree::Hierarchy, "clear-selection", session);
            }
        }
        self.focused_row(frames, snapshot, session)
    }

    fn focused_row(
        &self,
        frames: &WindowInputFrames,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let (tree, element, window) = self.focus?;
        if !snapshot
            .documents()
            .iter()
            .any(|document| document.focused.get() == Some(element))
        {
            return None;
        }
        let frame = frames.get(WindowId(window))?;
        if !frame.focused() || frame.focus_lost() {
            return None;
        }
        let key = frame.key_transitions().iter().find(|key| {
            key.pressed
                && !key.modifiers.control
                && !key.modifiers.meta
                && !key.modifiers.alt
                && (!key.modifiers.shift
                    || matches!(
                        key.control_path.as_str(),
                        "Keyboard/Delete" | "Keyboard/Backspace"
                    ))
                && (matches!(
                    key.control_path.as_str(),
                    "Keyboard/F2" | "Keyboard/Delete" | "Keyboard/Backspace"
                ) || (tree == Tree::Structure && key.control_path == "Keyboard/Escape"))
        })?;
        let command = match key.control_path.as_str() {
            "Keyboard/F2" => "rename",
            "Keyboard/Escape" => "clear-selection",
            _ => "delete",
        };
        Self::edit(tree, command, session)
    }

    pub fn command(
        &self,
        action: UiActionId,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        // Edit > Rename always renames the world node, as in Slint.
        if action == UiActionId::from_name("rename") {
            return Self::edit(Tree::Hierarchy, "rename", session);
        }
        if !self.edit_context(&session.read().snapshot) {
            return None;
        }
        let command = ["duplicate", "delete"]
            .into_iter()
            .find(|command| UiActionId::from_name(command) == action)?;
        Self::edit(Tree::Structure, command, session)
    }

    pub fn configure_menu(&self, menus: &mut [WindowMenu], snapshot: &EditorPanelSnapshot) {
        if !self.edit_context(snapshot) {
            return;
        }
        let panel = AssetStructurePanel::from_snapshot(snapshot);
        let enabled = panel.authorable
            && !panel.selected_id.is_empty()
            && !snapshot.play_session_state.is_active();
        if let Some(menu) = menus.iter_mut().find(|menu| menu.id == "menu-edit") {
            for entry in &mut menu.entries {
                if let WindowMenuEntry::Item(item) = entry {
                    if matches!(item.id.as_str(), "duplicate" | "delete") {
                        item.enabled = enabled;
                    }
                }
            }
        }
    }

    fn edit_context(&self, snapshot: &EditorPanelSnapshot) -> bool {
        self.edit_target.as_ref().is_some_and(|(project, asset)| {
            project == &snapshot.project_path && asset == &snapshot.selected_asset_id
        })
    }

    fn edit(tree: Tree, command: &str, session: &SessionHandle) -> Option<Result<(), String>> {
        let snapshot = session.read().snapshot;
        if snapshot.play_session_state.is_active() {
            return Some(Ok(()));
        }
        let command = command.to_owned();
        if tree == Tree::Hierarchy {
            let selected = snapshot.selected_node_ids.clone();
            if command == "rename" {
                if selected.len() == 1 {
                    session.with_session(move |session| session.begin_node_rename(&selected[0]))?;
                }
                return Some(Ok(()));
            }
            return Some(crate::actions::result(session.command(move |session| {
                match command.as_str() {
                    "clear-selection" => session.clear_selection(),
                    "duplicate" => session.duplicate_node_selection(),
                    _ => session.delete_node_selection(),
                }
            })?));
        }
        let panel = AssetStructurePanel::from_snapshot(&snapshot);
        if panel.asset_id.is_empty() {
            return Some(Ok(()));
        }
        if command == "clear-selection" {
            return Some(crate::actions::result(
                session.command(|session| session.select_asset_structure_row(""))?,
            ));
        }
        if !panel.authorable || panel.selected_id.is_empty() {
            return Some(Ok(()));
        }
        if command == "rename" {
            session.with_session(|session| session.begin_ui_element_rename())?;
            return Some(Ok(()));
        }
        Some(crate::actions::result(session.command(move |session| {
            if command == "duplicate" {
                session
                    .duplicate_ui_element(&panel.asset_id, &panel.selected_id)
                    .0
            } else {
                session.delete_ui_element(&panel.asset_id, &panel.selected_id)
            }
        })?))
    }
}

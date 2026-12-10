//! The inspector's More menu and the project list's right-click context
//! menu. Handles both authored popups and native `WindowMenus` hosts.

use std::path::PathBuf;

use acacia_launcher::presentation::{movable_to_trash, removable_from_list};
use acacia_ui_api::{
    UiActionId, UiActionPayloadData, UiCommandId, UiCommandResultValueData, UiDocumentInstanceId, UiElementId,
    UiEventId, UiEventPhase, UiPointerButton,
};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowContextMenuId, WindowContextMenuResult, WindowMenu, WindowMenuEntry, WindowMenuItem};

use crate::commands;
use crate::state::LauncherState;

/// What the authored popup is asked to do next.
#[derive(Clone, Copy)]
enum Change {
    /// Open against the More button.
    Open(UiElementId),
    Close,
}

/// Outcome for a pending `"project-menu"` popup open event.
pub(crate) enum PopupRequest {
    None,
    CloseAuthored,
    NativeOrAuthored { target_path: PathBuf, menu: WindowMenu },
}

#[derive(Clone, Default)]
pub(crate) struct Menu {
    /// The menu popup, once the document has said which element it is.
    popup: Option<UiElementId>,
    /// The question that asks the document for the menu popup.
    lookup: Option<UiCommandId>,
    change: Option<Change>,
    /// True when `#more-actions` initiated the pending popup open.
    button_opened: bool,
    /// Tracks secondary presses in `#projects`: `Some(true)` on a card,
    /// `Some(false)` on a section header or empty list background.
    context_card_hit: Option<bool>,
    /// Deferred popup open event processed after the frame's input batch.
    pending_popup: Option<UiActionEvent>,
    /// Active native context menu id and project path while awaiting a pick.
    active_native: Option<(WindowContextMenuId, PathBuf)>,
}

impl Menu {
    /// Ask a newly mounted document for its menu popup.
    pub(crate) fn mount(&mut self, commands: &mut UiPresentationCommands, document: UiDocumentInstanceId) {
        *self = Self {
            lookup: Some(commands.find_element(document, "project-menu")),
            ..Self::default()
        };
    }

    /// Take the menu popup from the snapshot that answers for it.
    pub(crate) fn poll(&mut self, snapshot: &UiPresentationSnapshot) {
        if let Some(result) = self.lookup.and_then(|lookup| snapshot.result(lookup)) {
            if let Ok(UiCommandResultValueData::Element(element)) = result.value.data() {
                self.popup = Some(element);
            }
            self.lookup = None;
        }
    }

    /// Follow one UI action: More opens the menu, secondary clicks on a
    /// project card select it for the context menu, and menu commands close it.
    pub(crate) fn follow(&mut self, event: &UiActionEvent, state: &mut LauncherState) {
        if event.what() == (UiEventId::Press, UiEventPhase::Start)
            && matches!(
                event.payload(),
                Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Secondary
            )
        {
            self.button_opened = false;
            if let Some(key) = event.item_text_key() {
                if !key.starts_with("header:") && event.authored_id() != "section-header" {
                    state.select(key);
                    self.context_card_hit = Some(true);
                } else {
                    self.context_card_hit = Some(false);
                }
            } else if event.authored_id() == "projects" {
                self.context_card_hit = Some(false);
            }
            return;
        }
        if event.authored_id() == "project-menu" {
            match event.what() {
                (UiEventId::Popup, UiEventPhase::Start) => {
                    self.pending_popup = Some(event.clone());
                }
                (UiEventId::Popup, UiEventPhase::End)
                    if self
                        .pending_popup
                        .as_ref()
                        .is_some_and(|pending| pending.source() == event.source()) =>
                {
                    self.pending_popup = None;
                }
                _ => {}
            }
            return;
        }
        let Some(UiActionPayloadData::Command(command)) = event.payload() else {
            return;
        };
        let named = |name| command.action == UiActionId::from_name(name);
        if named("more-actions") {
            self.change = Some(Change::Open(event.source()));
            self.button_opened = true;
        } else if named("open-editor")
            || named("reveal")
            || named("copy-path")
            || named("locate-project")
            || named("remove-project")
            || named("trash-project")
        {
            self.change = Some(Change::Close);
        }
    }

    /// Resolve completed native menu picks against `state` and build the menu
    /// descriptor if a popup open arrived this frame.
    pub(crate) fn finish_batch(
        &mut self,
        state: &mut LauncherState,
        results: Vec<WindowContextMenuResult>,
    ) -> PopupRequest {
        for result in results {
            let Some((active_id, _)) = self.active_native.as_ref() else {
                break;
            };
            if result.id != *active_id {
                continue;
            }
            let (_, target_path) = self.active_native.take().unwrap();
            if let Ok(Some(command)) = result.result
                && state
                    .controller
                    .selection()
                    .is_some_and(|project| project.path == target_path)
            {
                commands::run(state, &command, None);
            }
        }
        let Some(_) = self.pending_popup.take() else {
            return PopupRequest::None;
        };
        let from_button = std::mem::take(&mut self.button_opened);
        let from_card = std::mem::take(&mut self.context_card_hit) == Some(true);
        if !from_button && !from_card {
            return PopupRequest::CloseAuthored;
        }
        let Some(project) = state.controller.selection() else {
            return PopupRequest::CloseAuthored;
        };
        PopupRequest::NativeOrAuthored {
            target_path: project.path.clone(),
            menu: build_project_menu(state, project),
        }
    }

    pub(crate) fn opened_native(&mut self, id: WindowContextMenuId, target_path: PathBuf) {
        self.active_native = Some((id, target_path));
        self.change = Some(Change::Close);
    }

    pub(crate) fn close_authored(&mut self) {
        self.change = Some(Change::Close);
    }

    /// Open or close the menu as asked, once the document has said which
    /// element it is.
    pub(crate) fn apply(&mut self, commands: &mut UiPresentationCommands) {
        let Some(popup) = self.popup else {
            return;
        };
        match self.change.take() {
            Some(Change::Open(anchor)) => {
                commands.open_popup(popup, Some(anchor));
            }
            Some(Change::Close) => {
                commands.close_popup(popup);
            }
            None => {}
        }
    }

    /// Whether `apply` has something to send.
    pub(crate) fn changing(&self) -> bool {
        self.change.is_some() && self.popup.is_some()
    }
}

fn build_project_menu(state: &LauncherState, project: &acacia_launcher::project::ProjectInfo) -> WindowMenu {
    let present = !project.missing;
    let busy = state.editor_busy(&project.path);
    let blocked = state.open_blocked.is_some();
    let can_open = !busy && !blocked && present && project.valid;
    let can_remove = !busy && removable_from_list(project.external, project.missing);
    let can_trash = !busy && movable_to_trash(project.missing);
    let mut entries = vec![
        WindowMenuEntry::Item(WindowMenuItem::new("open-editor", "Open in Editor", can_open)),
        WindowMenuEntry::Item(WindowMenuItem::new("reveal", "Reveal in Finder", present)),
        WindowMenuEntry::Item(WindowMenuItem::new("copy-path", "Copy Path", true)),
        WindowMenuEntry::Separator,
    ];
    if project.missing {
        entries.push(WindowMenuEntry::Item(WindowMenuItem::new(
            "locate-project",
            "Locate…",
            !state.folder_open,
        )));
    }
    entries.push(WindowMenuEntry::Item(WindowMenuItem::new(
        "remove-project",
        "Remove from List…",
        can_remove,
    )));
    entries.push(WindowMenuEntry::Item(WindowMenuItem::new(
        "trash-project",
        "Move to Trash…",
        can_trash,
    )));
    WindowMenu::new("project-menu", "Project", entries)
}

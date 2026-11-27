//! The inspector's More menu. The markup cannot open a popup from a primary
//! press, so More opens it against itself from here, and choosing one of its
//! items closes it.

use acacia_ui_api::{
    UiActionId, UiActionPayloadData, UiCommandId, UiCommandResultValueData, UiDocumentInstanceId, UiElementId,
};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};

/// What the menu is asked to do next.
#[derive(Clone, Copy)]
enum Change {
    /// Open against the More button.
    Open(UiElementId),
    Close,
}

#[derive(Clone, Default)]
pub(crate) struct Menu {
    /// The menu popup, once the document has said which element it is.
    popup: Option<UiElementId>,
    /// The question that asks the document for the menu popup.
    lookup: Option<UiCommandId>,
    change: Option<Change>,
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

    /// Follow one UI action: More opens the menu, and its items close it.
    pub(crate) fn follow(&mut self, event: &UiActionEvent) {
        let Some(UiActionPayloadData::Command(command)) = event.payload() else {
            return;
        };
        let named = |name| command.action == UiActionId::from_name(name);
        if named("more-actions") {
            self.change = Some(Change::Open(event.source()));
        } else if named("remove-project") || named("trash-project") {
            self.change = Some(Change::Close);
        }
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

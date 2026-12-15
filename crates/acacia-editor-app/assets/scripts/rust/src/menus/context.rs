//! The context menus, run as the bar menus are. Slint raises a context menu
//! as the same `PopupMenuImpl` (`menus.slint`), so it takes the same keys,
//! follows the pointer the same way and activates an item on the same
//! release.

use acacia_ui_api::{
    UIActionPayloadData, UIDocumentInstanceId, UIEventId, UIEventPhase, UIPointerButton, UIPopupReason,
};
use acacia_ui_script::{UIActionEvent, UICollectionRows, UIPresentationCommands};
use acacia_window::WindowMenu;

use super::{Level, Menus, model, rows};
use crate::elements::Elements;

/// Each context menu, then the submenus it opens.
const CHAINS: [&[&str]; 7] = [
    &["hierarchy-menu", "hierarchy-create-menu"],
    &["structure-menu", "structure-add-menu"],
    &[
        "asset-context",
        "asset-context-create",
        "asset-context-data",
        "asset-context-view",
    ],
    &["inspector-component-menu"],
    &["inspector-overrides-menu"],
    &["inspector-more-menu"],
    &["graph-context"],
];

/// How long a menu is open before a release over an item pressed elsewhere
/// activates it: `MenuItemBase`'s `animation-tick() - open-time > 300ms`.
const RELEASE_AFTER: f64 = 0.3;

/// The context menu `group` raises, when it raises one.
pub(super) fn root(group: &str) -> Option<&'static str> {
    CHAINS.iter().map(|chain| chain[0]).find(|root| *root == group)
}

/// The popup named `id`, bar or context menu.
pub(super) fn group(id: &str) -> Option<&'static str> {
    model::popups()
        .chain(CHAINS.iter().flat_map(|chain| chain.iter().copied()))
        .find(|group| *group == id)
}

impl Menus {
    /// A context menu the engine raised becomes the open menu, which takes
    /// focus and the keys as Slint's `show_popup` does.
    pub(super) fn raised(
        &mut self,
        event: &UIActionEvent,
        elements: &Elements,
        commands: &mut UIPresentationCommands,
    ) -> bool {
        if event.what() != (UIEventId::Popup, UIEventPhase::Start) {
            return false;
        }
        let Some(UIActionPayloadData::Popup(opened)) = event.payload() else {
            return false;
        };
        if matches!(opened.reason, UIPopupReason::Hover | UIPopupReason::Focus) {
            return false;
        }
        if self.dismissed_click_away {
            commands.close_popup(opened.popup);
            return true;
        }
        let Some(root) = CHAINS
            .iter()
            .map(|chain| chain[0])
            .find(|root| elements.get(root) == Some(opened.popup))
        else {
            return false;
        };
        // A context menu built disabled does not open, as a Slint
        // `ContextMenuArea` that its area does not show.
        if super::lookup(&self.model, &self.context, root).is_some_and(|menu| !menu.enabled) {
            commands.close_popup(opened.popup);
            return true;
        }
        if self.levels.first().is_some_and(|open| open.group == root) {
            self.close_from(1, elements, commands);
            self.levels[0] = Level::new(root, self.now);
        } else {
            if self.levels.is_empty() {
                self.restore = self.focused;
            }
            self.close_from(0, elements, commands);
            self.levels.push(Level::new(root, self.now));
        }
        self.focus = 0;
        self.text_owner = false;
        self.quiet = false;
        self.anchors_due = true;
        commands.clear_focus(event.window());
        true
    }

    /// A release over an item activates it, whichever button it is: one
    /// pressed on the item itself, or one pressed elsewhere, such as on a
    /// bar menu's title, once the menu has been open 300 ms. A context menu
    /// opens as the press that raised it lets go, so no release is left over
    /// from that press.
    /// A primary press and release on an item is the click it runs anyway.
    pub(super) fn released(
        &mut self,
        event: &UIActionEvent,
        elements: &Elements,
        commands: &mut UIPresentationCommands,
    ) -> bool {
        let Some(UIActionPayloadData::Pointer(pointer)) = event.payload() else {
            return false;
        };
        let Some((group, index)) = self.hovered else {
            return false;
        };
        if event.what() != (UIEventId::Press, UIEventPhase::End) {
            return false;
        }
        let Some(level) = self.levels.iter().position(|open| open.group == group) else {
            return false;
        };
        if event.authored_id() == "menu-command" {
            if pointer.button == UIPointerButton::Primary || self.row_of(event, elements) != Some((level, index)) {
                return false;
            }
        } else if self.now - self.levels[level].opened <= RELEASE_AFTER {
            return false;
        }
        let Some(row) = self.enabled_row(group, index) else {
            return false;
        };
        self.activate(level, row, None, elements, commands);
        true
    }

    /// Publishes the rows of the context menus, built for what each was
    /// raised on, with the highlighted row marked.
    pub fn publish_context(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        menus: Vec<WindowMenu>,
        rows: &mut UICollectionRows,
        elements: &Elements,
    ) {
        self.context = menus;
        for group in CHAINS.iter().flat_map(|chain| chain.iter().copied()) {
            let records = rows::records(
                super::lookup(&self.model, &self.context, group),
                self.current(group),
                false,
            );
            rows.publish(commands, document, group, records);
        }
        if std::mem::take(&mut self.anchors_due) {
            let Some(root) = self.levels.first().map(|open| open.group) else {
                return;
            };
            if let Some(popup) = elements.get(root) {
                self.request_anchors(commands, popup, root);
            }
        }
    }
}

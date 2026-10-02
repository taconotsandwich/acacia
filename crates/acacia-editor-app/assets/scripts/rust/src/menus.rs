use acacia_ui::script::{
    UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiPopupCloseReason,
    UiPopupOpenReason,
};
use acacia_window::{WindowKeyTransition, WindowMenu, WindowMenuEntry};

use crate::{collection_elements::CollectionElements, elements::Elements, presentation};

pub(crate) mod assets;
pub mod model;
pub(crate) mod nodes;
mod rows;

pub(crate) use rows::row;
use rows::{entry_key, row_with, step};

/// How long a row stays highlighted before its submenu opens, or before the
/// submenu open beside it closes: Slint's `open-sub-menu-after-timeout`.
const SUBMENU_DELAY: f64 = 0.5;

/// One open popup of the menu chain: the bar menu, then each submenu.
#[derive(Clone)]
struct Level {
    group: &'static str,
    /// The highlighted row, Slint's `current-highlight`.
    current: Option<usize>,
    /// When the submenu timer started. It runs until it fires, a row is
    /// chosen or a key is pressed, and highlighting a row does not restart it.
    since: Option<f64>,
}

impl Level {
    fn new(group: &'static str) -> Self {
        Self {
            group,
            current: None,
            since: None,
        }
    }
}

/// What choosing an enabled row does.
enum Row {
    Item(String),
    Menu(&'static str),
}

/// What one frame brings the menus of a window.
pub struct MenuFrame<'a> {
    pub now: f64,
    /// The keys pressed in the window this frame.
    pub presses: &'a [WindowKeyTransition],
    /// Whether a pointer moved in the window this frame.
    pub moved: bool,
    /// The element holding focus in the document.
    pub focused: Option<UiElementId>,
}

/// The authored menu bar, run as Slint's `MenuBarImpl` and `PopupMenuImpl`.
#[derive(Clone, Default)]
pub struct Menus {
    levels: Vec<Level>,
    /// The level the keyboard drives: the Slint popup holding focus.
    focus: usize,
    activated: Option<(String, bool)>,
    text_owner: bool,
    /// The title a press showed, so the click it completes shows nothing.
    pressed: Option<&'static str>,
    /// What held focus when the menu opened, given focus back once it closes.
    restore: Option<UiElementId>,
    focused: Option<UiElementId>,
    model: Vec<WindowMenu>,
    /// The submenu rows, which a submenu opened from the keyboard opens
    /// against.
    anchors: CollectionElements,
    /// A menu closed and the pointer has not moved since, so the title under
    /// it shows no hover.
    quiet: bool,
    /// The popups up on the document, tooltips aside.
    popups: Vec<UiElementId>,
    /// A popup closed on this frame's Escape.
    escaped: bool,
}

impl Menus {
    /// Follows the popups the engine opens and closes. A menu closed by
    /// Escape or a press away gives focus back, and any popup that is up
    /// keeps the editor's shortcut scope out, as Slint's popups do.
    pub fn observe(
        &mut self,
        event: &UiActionEvent,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> bool {
        match event.payload() {
            Some(UiActionPayloadData::PopupOpened(opened)) => {
                if !matches!(
                    opened.reason,
                    UiPopupOpenReason::Hover | UiPopupOpenReason::Focus
                ) && !self.popups.contains(&opened.popup)
                {
                    self.popups.push(opened.popup);
                }
                false
            }
            Some(UiActionPayloadData::PopupClosed(closed)) => {
                self.popups.retain(|popup| *popup != closed.popup);
                self.escaped |= closed.reason == UiPopupCloseReason::Escape;
                let Some(level) = self
                    .levels
                    .iter()
                    .position(|open| elements.get(open.group) == Some(closed.popup))
                else {
                    return false;
                };
                if level == 0 {
                    self.finish(commands);
                } else {
                    self.levels.truncate(level);
                    self.focus = self.focus.min(level - 1);
                }
                true
            }
            _ => false,
        }
    }

    /// Runs a press, hover or click on a menu title or row.
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
        text_focused: bool,
        now: f64,
    ) -> bool {
        let kind = event.kind();
        if kind == UiActionKind::PointerDown {
            self.pressed = None;
        }
        if let Some(group) = model::GROUPS
            .iter()
            .map(|(_, group)| *group)
            .find(|group| event.authored_id().strip_suffix("-open") == Some(*group))
        {
            let show = match kind {
                // Slint's `MenuBarItem` shows its menu as the press lands.
                UiActionKind::PointerDown => {
                    self.pressed = Some(group);
                    true
                }
                // Moving along the bar while a menu is up shows the menu
                // under the pointer instead.
                UiActionKind::PointerEnter => {
                    self.levels.first().is_some_and(|open| open.group != group)
                }
                UiActionKind::Command => self.pressed.take() != Some(group),
                _ => false,
            };
            if show {
                self.show(
                    group,
                    event.source(),
                    event.window(),
                    elements,
                    commands,
                    text_focused,
                );
            }
            return show || kind == UiActionKind::Command;
        }
        if event.authored_id() != "menu-command" {
            return false;
        }
        let Some(level) = event.action.collection_view.get().and_then(|view| {
            self.levels
                .iter()
                .position(|open| elements.get(open.group) == Some(view))
        }) else {
            return false;
        };
        let group = self.levels[level].group;
        let Some(index) = event.item_text_key().and_then(|key| {
            find(&self.model, group)?
                .entries
                .iter()
                .enumerate()
                .position(|(index, entry)| entry_key(index, entry) == key)
        }) else {
            return false;
        };
        let row = self.enabled_row(group, index);
        match kind {
            // A row the pointer moves on becomes current and starts the
            // submenu timer, unless the timer already runs.
            UiActionKind::PointerEnter | UiActionKind::PointerMove if row.is_some() => {
                let open = &mut self.levels[level];
                if open.current == Some(index) {
                    return false;
                }
                open.current = Some(index);
                open.since.get_or_insert(now);
                self.focus = level;
                true
            }
            UiActionKind::PointerExit
                if row.is_some() && self.levels[level].current == Some(index) =>
            {
                self.levels[level].current = None;
                true
            }
            // A submenu opens as its row is pressed.
            UiActionKind::PointerDown => {
                if let Some(Row::Menu(child)) = row {
                    self.activate(
                        level,
                        Row::Menu(child),
                        Some(event.source()),
                        elements,
                        commands,
                    );
                }
                true
            }
            UiActionKind::Command => {
                if let Some(row) = row {
                    self.activate(level, row, Some(event.source()), elements, commands);
                }
                true
            }
            _ => false,
        }
    }

    /// Runs the open menu's keys and its submenu timers, and notes what holds
    /// focus while no menu is open.
    pub fn frame(
        &mut self,
        frame: MenuFrame,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> bool {
        let mut changed = false;
        if self.quiet && frame.moved {
            self.quiet = false;
            changed = true;
        }
        if self.levels.is_empty() {
            self.focused = frame.focused;
            return changed;
        }
        changed |= self.keys(frame.presses, elements, commands);
        while let Some(level) = self.levels.iter().position(|open| {
            open.since
                .is_some_and(|since| frame.now - since >= SUBMENU_DELAY)
        }) {
            changed = true;
            let open = &mut self.levels[level];
            open.since = None;
            let (group, current) = (open.group, open.current);
            match current.map(|index| self.enabled_row(group, index)) {
                Some(Some(Row::Menu(child))) => {
                    self.submenu(level, child, None, elements, commands)
                }
                Some(_) => self.close_from(level + 1, elements, commands),
                None => {}
            }
        }
        changed
    }

    /// The keys of `PopupMenuImpl`, which the popup holding focus takes. Any
    /// key stops its submenu timer, and Escape is the engine's to handle.
    fn keys(
        &mut self,
        presses: &[WindowKeyTransition],
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> bool {
        let mut changed = false;
        for key in presses {
            let level = self.focus;
            let Some(open) = self.levels.get_mut(level) else {
                break;
            };
            open.since = None;
            let (group, current) = (open.group, open.current);
            let chosen = current.and_then(|index| self.enabled_row(group, index));
            match key.control_path.as_str() {
                path @ ("Keyboard/ArrowUp" | "Keyboard/ArrowDown") => {
                    let entries = find(&self.model, group).map_or(&[][..], |menu| &menu.entries);
                    if entries.is_empty() {
                        continue;
                    }
                    self.levels[level].current =
                        Some(step(entries, current, path == "Keyboard/ArrowUp"));
                }
                "Keyboard/Enter" => {
                    let Some(row) = chosen else {
                        continue;
                    };
                    self.activate(level, row, None, elements, commands);
                }
                "Keyboard/ArrowRight" => {
                    let Some(Row::Menu(child)) = chosen else {
                        continue;
                    };
                    self.submenu(level, child, None, elements, commands);
                }
                // Left closes a submenu. Slint's closes a bar menu too, which
                // `menus.slint` marks as a TODO: "should close only if this
                // menu is a sub menu".
                "Keyboard/ArrowLeft" if level > 0 => self.close_from(level, elements, commands),
                _ => continue,
            }
            changed = true;
        }
        changed
    }

    /// Shows `group` from its title, as Slint's `MenuBarImpl` does on a press.
    fn show(
        &mut self,
        group: &'static str,
        title: UiElementId,
        window: u64,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
        text_focused: bool,
    ) {
        if self.levels.is_empty() {
            // Slint's `show_popup` takes focus from what had it, and closing
            // the popup gives it back.
            self.text_owner = text_focused;
            self.restore = self.focused;
            commands.clear_focus(window);
        }
        self.quiet = false;
        if self.levels.first().is_some_and(|open| open.group == group) {
            // Shown again, the open menu starts afresh.
            self.close_from(1, elements, commands);
            self.levels[0] = Level::new(group);
            self.focus = 0;
            return;
        }
        self.open(0, group, Some(title), elements, commands);
    }

    /// Opens `group` at `level` against `anchor`, in place of what was open
    /// there.
    fn open(
        &mut self,
        level: usize,
        group: &'static str,
        anchor: Option<UiElementId>,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) {
        self.close_from(level, elements, commands);
        self.levels.push(Level::new(group));
        self.focus = level;
        let Some(popup) = elements.get(group) else {
            return;
        };
        if let Some(anchor) = anchor {
            commands.declare_access(anchor);
        }
        commands.open_popup(popup, anchor);
        let entries = find(&self.model, group).map_or(&[][..], |menu| &menu.entries);
        for entry in entries {
            if let WindowMenuEntry::Menu(child) = entry {
                self.anchors.request(
                    commands,
                    popup,
                    format!("{group}/{}", child.id),
                    &format!("submenu:{}", child.id),
                    "menu-row",
                    true,
                );
            }
        }
    }

    /// Opens the submenu `child` of a row at `level` beside that row, unless
    /// it is the submenu already open there. It opens against the row's
    /// whole 32 px, as Slint shows a submenu at its row's y, or else against
    /// `anchor`, the row's button.
    fn submenu(
        &mut self,
        level: usize,
        child: &'static str,
        anchor: Option<UiElementId>,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) {
        if self
            .levels
            .get(level + 1)
            .is_some_and(|open| open.group == child)
        {
            return;
        }
        let anchor = self
            .anchors
            .get(&format!("{}/{child}", self.levels[level].group))
            .or(anchor);
        self.open(level + 1, child, anchor, elements, commands);
    }

    /// Chooses a row at `level`: a submenu opens, and an item runs and closes
    /// the whole menu.
    fn activate(
        &mut self,
        level: usize,
        row: Row,
        anchor: Option<UiElementId>,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) {
        self.levels[level].since = None;
        match row {
            Row::Menu(child) => self.submenu(level, child, anchor, elements, commands),
            Row::Item(id) => {
                self.activated = Some((id, self.text_owner));
                self.close_from(0, elements, commands);
                self.finish(commands);
            }
        }
    }

    /// Closes the popups from `level` on; closing one closes what it opened.
    fn close_from(
        &mut self,
        level: usize,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) {
        if let Some(popup) = self
            .levels
            .get(level)
            .and_then(|open| elements.get(open.group))
        {
            commands.close_popup(popup);
        }
        self.levels.truncate(level);
        self.focus = self.focus.min(level.saturating_sub(1));
    }

    /// Forgets the closed menu and gives focus back, as Slint's
    /// `close_popup_impl` restores `focus_item_in_parent`.
    fn finish(&mut self, commands: &mut UiPresentationCommands) {
        self.levels.clear();
        self.focus = 0;
        self.quiet = true;
        if let Some(element) = self.restore.take() {
            commands.focus(element);
        }
    }

    fn enabled_row(&self, group: &str, index: usize) -> Option<Row> {
        match find(&self.model, group)?.entries.get(index)? {
            WindowMenuEntry::Item(item) if item.enabled_for(self.text_owner) => {
                Some(Row::Item(item.id.clone()))
            }
            WindowMenuEntry::Menu(menu) if menu.enabled => model::GROUPS
                .iter()
                .map(|(_, group)| *group)
                .find(|group| *group == menu.id)
                .map(Row::Menu),
            _ => None,
        }
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.anchors.poll(snapshot)
    }

    pub fn is_open(&self) -> bool {
        !self.levels.is_empty()
    }

    /// Whether a popup is up, menu or not, tooltips aside.
    pub fn popup_open(&self) -> bool {
        !self.levels.is_empty() || !self.popups.is_empty()
    }

    /// Whether this frame's Escape closed a popup, so nothing else takes it.
    pub fn take_escaped(&mut self) -> bool {
        std::mem::take(&mut self.escaped)
    }

    /// The time left until a submenu timer fires.
    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        self.levels
            .iter()
            .filter_map(|open| open.since)
            .map(|since| (since + SUBMENU_DELAY - now).max(0.0))
            .reduce(f64::min)
    }

    pub fn take_action(&mut self) -> Option<(String, bool)> {
        self.activated.take()
    }

    pub fn text_focused(&self, current: bool) -> bool {
        if self.levels.is_empty() {
            current
        } else {
            self.text_owner
        }
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        menus: &[WindowMenu],
        menu_bar: bool,
        text_focused: bool,
        rows: &mut UiCollectionRows,
    ) {
        self.model = menus.to_vec();
        presentation::flag(commands, document, "authored-menu-bar", menu_bar);
        presentation::text(
            commands,
            document,
            "menu-bar-class",
            if !self.levels.is_empty() {
                "open"
            } else if self.quiet {
                "quiet"
            } else {
                ""
            },
        );
        let text_focused = self.text_focused(text_focused);
        for (title, group) in model::GROUPS {
            presentation::text(commands, document, group, title);
            let current = self
                .levels
                .iter()
                .find(|open| open.group == group)
                .and_then(|open| open.current);
            let records = find(menus, group)
                .map(|menu| {
                    menu.entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| !matches!(entry, WindowMenuEntry::System(_)))
                        .map(|(index, entry)| {
                            let class = if current == Some(index) {
                                "current"
                            } else {
                                ""
                            };
                            row_with(index, entry, text_focused, class)
                        })
                        .collect()
                })
                .unwrap_or_default();
            rows.publish(commands, document, group, records);
        }
    }
}

pub(crate) fn find<'a>(menus: &'a [WindowMenu], id: &str) -> Option<&'a WindowMenu> {
    for menu in menus {
        if menu.id == id {
            return Some(menu);
        }
        for entry in &menu.entries {
            if let WindowMenuEntry::Menu(child) = entry {
                if let Some(found) = find(std::slice::from_ref(child), id) {
                    return Some(found);
                }
            }
        }
    }
    None
}

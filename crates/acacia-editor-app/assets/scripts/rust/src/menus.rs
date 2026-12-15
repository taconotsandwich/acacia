use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiPopupReason};
use acacia_ui_script::{UICollectionRows, UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowKeyPress, WindowMenu, WindowMenuEntry};

use crate::{collection_elements::CollectionElements, elements::Elements, presentation};

pub(crate) mod assets;
mod context;
mod declared;
mod keys;
pub mod model;
pub(crate) mod nodes;
mod rows;

use rows::entry_key;
pub(crate) use rows::shortcut_text;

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
    /// When it opened, which a release over an item pressed elsewhere waits
    /// on.
    opened: f64,
}

impl Level {
    fn new(group: &'static str, opened: f64) -> Self {
        Self {
            group,
            current: None,
            since: None,
            opened,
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
    pub presses: &'a [WindowKeyPress],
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
    now: f64,
    /// The context menus, as built for what each was raised on.
    context: Vec<WindowMenu>,
    /// The context menu item chosen, by its menu.
    chosen: Option<(&'static str, String)>,
    /// The row under the pointer, which a move highlights.
    hovered: Option<(&'static str, usize)>,
    /// A context menu opened whose submenu rows are not asked for yet.
    anchors_due: bool,
    /// A menu closed via ClickAway during the active pointer gesture.
    dismissed_click_away: bool,
}

impl Menus {
    pub fn is_bar_trigger(event: &UiActionEvent) -> bool {
        model::popups().any(|group| event.authored_id().strip_suffix("-open") == Some(group))
            || event.authored_id() == "project-switcher"
    }

    pub fn dismissed_click_away(&self) -> bool {
        self.dismissed_click_away
    }

    pub fn begin_events(
        &mut self,
        canvas: acacia_core::Entity,
        after_sequence: u64,
        events: &[UiActionEvent],
        elements: &Elements,
    ) {
        let mut open = self.is_open();
        for event in events {
            if event.canvas != canvas || event.sequence() <= after_sequence {
                continue;
            }
            if !open && event.what() == (UiEventId::Press, UiEventPhase::Start) {
                self.dismissed_click_away = false;
            }
            if open
                && event.what() == (UiEventId::Popup, UiEventPhase::End)
                && matches!(
                    event.payload(),
                    Some(UiActionPayloadData::Popup(closed))
                        if closed.reason == UiPopupReason::ClickAway
                            && self.levels.iter().any(|item| elements.get(item.group) == Some(closed.popup))
                )
            {
                self.dismissed_click_away = true;
                open = false;
            }
        }
    }

    pub fn finish_events(&mut self, canvas: acacia_core::Entity, after_sequence: u64, events: &[UiActionEvent]) {
        if !self.is_open()
            && events.iter().any(|event| {
                event.canvas == canvas
                    && event.sequence() > after_sequence
                    && matches!(
                        event.what(),
                        (UiEventId::Press, UiEventPhase::End | UiEventPhase::Cancel)
                            | (UiEventId::Click, UiEventPhase::End)
                    )
            })
        {
            self.dismissed_click_away = false;
        }
    }
    /// Follows the popups the engine opens and closes and the releases over
    /// menu items. A menu closed by Escape or a press away gives focus back,
    /// and any popup that is up keeps the editor's shortcut scope out, as
    /// Slint's popups do.
    pub fn observe(
        &mut self,
        event: &UiActionEvent,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
        now: f64,
    ) -> bool {
        self.now = now;
        if self.raised(event, elements, commands) || self.released(event, elements, commands) {
            return true;
        }
        match event.payload() {
            Some(UiActionPayloadData::Popup(opened)) if event.what() == (UiEventId::Popup, UiEventPhase::Start) => {
                if !matches!(opened.reason, UiPopupReason::Hover | UiPopupReason::Focus)
                    && !self.popups.contains(&opened.popup)
                {
                    self.popups.push(opened.popup);
                }
                false
            }
            Some(UiActionPayloadData::Popup(closed)) if event.what() == (UiEventId::Popup, UiEventPhase::End) => {
                self.popups.retain(|popup| *popup != closed.popup);
                // The Escape that closes the component picker goes on to the
                // editor scope and clears the selection, as in Slint.
                self.escaped |= closed.reason == UiPopupReason::Escape
                    && elements.get("component-picker-popup") != Some(closed.popup);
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
                    self.forget_hover();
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
        self.now = now;
        let kind = event.what();
        if kind == (UiEventId::Press, UiEventPhase::Start) {
            self.pressed = None;
        }
        let bar_group = model::popups().find(|group| event.authored_id().strip_suffix("-open") == Some(*group));
        let switcher = (event.authored_id() == "project-switcher").then_some("project-switcher-menu");
        if let Some(group) = bar_group.or(switcher) {
            let show = match kind {
                // Slint's `MenuBarItem` shows its menu as the press lands.
                (UiEventId::Press, UiEventPhase::Start) => {
                    self.pressed = Some(group);
                    true
                }
                // Moving along the bar while a bar menu is up shows the menu
                // under the pointer instead.
                (UiEventId::Hover, UiEventPhase::Start) if bar_group.is_some() => {
                    self.levels.first().is_some_and(|open| {
                        open.group != group
                            && open.group != "project-switcher-menu"
                            && context::root(open.group).is_none()
                    })
                }
                (UiEventId::Command, UiEventPhase::End) => self.pressed.take() != Some(group),
                _ => false,
            };
            if show {
                self.show(group, event.source(), event.window(), elements, commands, text_focused);
            }
            return show || kind == (UiEventId::Command, UiEventPhase::End);
        }
        let Some((level, index)) = self.row_of(event, elements) else {
            return false;
        };
        let group = self.levels[level].group;
        match kind {
            (UiEventId::Hover, UiEventPhase::Start) | (UiEventId::Hover, UiEventPhase::Update) => {
                self.hovered = Some((group, index));
            }
            (UiEventId::Hover, UiEventPhase::End) if self.hovered == Some((group, index)) => {
                self.hovered = None;
            }
            _ => {}
        }
        let row = self.enabled_row(group, index);
        match kind {
            // A row the pointer moves on becomes current and starts the
            // submenu timer, unless the timer already runs.
            (UiEventId::Hover, UiEventPhase::Start) | (UiEventId::Hover, UiEventPhase::Update) if row.is_some() => {
                let open = &mut self.levels[level];
                if open.current == Some(index) {
                    return false;
                }
                open.current = Some(index);
                open.since.get_or_insert(now);
                self.focus = level;
                true
            }
            (UiEventId::Hover, UiEventPhase::End) if row.is_some() && self.levels[level].current == Some(index) => {
                self.levels[level].current = None;
                true
            }
            // A submenu opens as its row is pressed.
            (UiEventId::Press, UiEventPhase::Start) => {
                if let Some(Row::Menu(child)) = row {
                    self.activate(level, Row::Menu(child), Some(event.source()), elements, commands);
                }
                true
            }
            (UiEventId::Command, UiEventPhase::End) => {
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
    pub fn frame(&mut self, frame: MenuFrame, elements: &Elements, commands: &mut UiPresentationCommands) -> bool {
        let mut changed = false;
        if self.quiet && frame.moved {
            self.quiet = false;
            changed = true;
        }
        self.now = frame.now;
        if self.levels.is_empty() {
            self.focused = frame.focused;
            return changed;
        }
        // Any move gives the highlight back to the row under the pointer,
        // whatever a key moved it to: `MenuItemBase` sets it on every move.
        if let Some((group, index)) = self.hovered.filter(|_| frame.moved) {
            let level = self.levels.iter().position(|open| open.group == group);
            if let Some(level) = level.filter(|_| self.enabled_row(group, index).is_some()) {
                let open = &mut self.levels[level];
                if open.current != Some(index) {
                    open.current = Some(index);
                    open.since.get_or_insert(frame.now);
                    self.focus = level;
                    changed = true;
                }
            }
        }
        changed |= self.keys(frame.presses, elements, commands);
        while let Some(level) = self
            .levels
            .iter()
            .position(|open| open.since.is_some_and(|since| frame.now - since >= SUBMENU_DELAY))
        {
            changed = true;
            let open = &mut self.levels[level];
            open.since = None;
            let (group, current) = (open.group, open.current);
            match current.map(|index| self.enabled_row(group, index)) {
                Some(Some(Row::Menu(child))) => self.submenu(level, child, None, elements, commands),
                Some(_) => self.close_from(level + 1, elements, commands),
                None => {}
            }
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
        self.dismissed_click_away = false;
        if self.levels.first().is_some_and(|open| open.group == group) {
            // Shown again, the open menu starts afresh.
            self.close_from(1, elements, commands);
            self.levels[0] = Level::new(group, self.now);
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
        self.levels.push(Level::new(group, self.now));
        self.focus = level;
        let Some(popup) = elements.get(group) else {
            return;
        };
        if let Some(anchor) = anchor {
            commands.declare_access(anchor);
        }
        commands.open_popup(popup, anchor);
        self.request_anchors(commands, popup, group);
    }

    /// Asks for the rows of `group`'s submenus, which a submenu opened from
    /// the keyboard opens against.
    fn request_anchors(&mut self, commands: &mut UiPresentationCommands, popup: UiElementId, group: &'static str) {
        let entries = lookup(&self.model, &self.context, group).map_or(&[][..], |menu| &menu.entries);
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
        if self.levels.get(level + 1).is_some_and(|open| open.group == child) {
            return;
        }
        let anchor = self
            .anchors
            .get(&format!("{}/{child}", self.levels[level].group))
            .or(anchor);
        self.open(level + 1, child, anchor, elements, commands);
    }

    /// Chooses a row at `level`: a submenu opens, and an item runs and closes
    /// the whole menu. A context menu's item is its owner's to run.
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
                match context::root(self.levels[0].group) {
                    Some(root) => self.chosen = Some((root, id)),
                    None => self.activated = Some((id, self.text_owner)),
                }
                self.close_from(0, elements, commands);
                self.finish(commands);
            }
        }
    }

    /// Closes the popups from `level` on; closing one closes what it opened.
    fn close_from(&mut self, level: usize, elements: &Elements, commands: &mut UiPresentationCommands) {
        if let Some(popup) = self.levels.get(level).and_then(|open| elements.get(open.group)) {
            commands.close_popup(popup);
        }
        self.levels.truncate(level);
        self.focus = self.focus.min(level.saturating_sub(1));
        self.forget_hover();
    }

    /// Forgets the row under the pointer once its menu is gone.
    fn forget_hover(&mut self) {
        if self
            .hovered
            .is_some_and(|(group, _)| !self.levels.iter().any(|open| open.group == group))
        {
            self.hovered = None;
        }
    }

    /// Forgets the closed menu and gives focus back, as Slint's
    /// `close_popup_impl` restores `focus_item_in_parent`.
    fn finish(&mut self, commands: &mut UiPresentationCommands) {
        self.levels.clear();
        self.focus = 0;
        self.quiet = true;
        self.hovered = None;
        if let Some(element) = self.restore.take() {
            commands.focus(element);
        }
    }

    fn enabled_row(&self, group: &str, index: usize) -> Option<Row> {
        match lookup(&self.model, &self.context, group)?.entries.get(index)? {
            WindowMenuEntry::Item(item) if item.enabled_for(self.text_owner) => Some(Row::Item(item.id.clone())),
            WindowMenuEntry::Menu(menu) if menu.enabled => context::group(&menu.id).map(Row::Menu),
            _ => None,
        }
    }

    /// The open level and the row a menu item's event comes from.
    fn row_of(&self, event: &UiActionEvent, elements: &Elements) -> Option<(usize, usize)> {
        if event.authored_id() != "menu-command" {
            return None;
        }
        let view = event.action.collection_view.get()?;
        let level = self
            .levels
            .iter()
            .position(|open| elements.get(open.group) == Some(view))?;
        let key = event.item_text_key()?;
        let index = lookup(&self.model, &self.context, self.levels[level].group)?
            .entries
            .iter()
            .enumerate()
            .position(|(index, entry)| entry_key(index, entry) == key)?;
        Some((level, index))
    }

    /// The highlighted row of `group`, while it is open.
    fn current(&self, group: &str) -> Option<usize> {
        self.levels
            .iter()
            .find(|open| open.group == group)
            .and_then(|open| open.current)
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

    /// The context menu item chosen, with the context menu it is from.
    pub fn take_chosen(&mut self) -> Option<(&'static str, String)> {
        self.chosen.take()
    }

    pub fn entries(&self) -> &[WindowMenu] {
        &self.model
    }

    pub fn text_focused(&self, current: bool) -> bool {
        if self.levels.is_empty() {
            current
        } else {
            self.text_owner
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        menus: &[WindowMenu],
        switcher: &WindowMenu,
        menu_bar: bool,
        text_focused: bool,
        rows: &mut UICollectionRows,
    ) {
        self.model = menus.to_vec();
        self.model.push(switcher.clone());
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
            let records = rows::records(find(menus, group), self.current(group), text_focused);
            rows.publish(commands, document, group, records);
        }
        let switcher_rows = rows::records(Some(switcher), self.current("project-switcher-menu"), text_focused);
        rows.publish(commands, document, "project-switcher-menu", switcher_rows);
        // A declared menu's slot takes its title, and a bar slot shows its
        // title only while a menu holds it.
        for slot in model::BAR_SLOTS.into_iter().chain(model::SUBMENU_SLOTS) {
            let menu = find(menus, slot);
            let title = menu.map_or("", |menu| menu.label.as_str());
            presentation::text(commands, document, slot, title);
            presentation::flag(commands, document, &format!("{slot}-shown"), menu.is_some());
            let records = rows::records(menu, self.current(slot), text_focused);
            rows.publish(commands, document, slot, records);
        }
    }
}

/// The menu `id`, from the bar's menus or else the context menus.
fn lookup<'a>(model: &'a [WindowMenu], context: &'a [WindowMenu], id: &str) -> Option<&'a WindowMenu> {
    find(model, id).or_else(|| find(context, id))
}

fn find<'a>(menus: &'a [WindowMenu], id: &str) -> Option<&'a WindowMenu> {
    for menu in menus {
        if menu.id == id {
            return Some(menu);
        }
        for entry in &menu.entries {
            if let WindowMenuEntry::Menu(child) = entry
                && let Some(found) = find(std::slice::from_ref(child), id)
            {
                return Some(found);
            }
        }
    }
    None
}

use std::collections::BTreeSet;

use acacia_editor::state::EditorPanelSnapshot;
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiPropertyId};
use acacia_ui_script::{
    UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_window::{WindowMenu, WindowMenuEntry};

use crate::{authoring::EditorAuthoring, dock::DockFrame, elements::Elements, follow_up::FollowUp, presentation};

const MAX_DEFAULT_PER_DYNAMIC_KIND: usize = 32;
const MAX_RESULTS: usize = 80;
const ROW_HEIGHT: f32 = 32.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteTarget {
    Command(String),
    Panel(String),
    Node(String),
    Asset(String),
}

#[derive(Clone, Debug)]
struct PaletteItem {
    key: String,
    label: String,
    label_lower: String,
    category: &'static str,
    icon: &'static str,
    shortcut: String,
    target: PaletteTarget,
}

pub enum PaletteEvent {
    Consumed,
    Activate(PaletteTarget),
}

/// Modal command palette searching commands, dock panels, world nodes, and assets.
#[derive(Clone, Default)]
pub struct CommandPalette {
    open: bool,
    dialog: Option<UiElementId>,
    query: String,
    selected: usize,
    focus_attempts: u8,
    scroll_to: bool,
    reset_scroll: bool,
    dirty: bool,
    viewport: Option<[f32; 2]>,
    catalog: Vec<PaletteItem>,
}

impl CommandPalette {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty || (self.open && self.focus_attempts > 0)
    }

    pub fn observe(&mut self, snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        if !self.open {
            self.viewport = None;
            return false;
        }
        let next = elements
            .get("command-palette-results")
            .and_then(|id| snapshot.element(id))
            .filter(|record| record.visible.get())
            .and_then(|record| record.rect.get().map(|rect| [record.scroll_y, rect.height.get()]));
        let changed = self.viewport != next;
        self.viewport = next;
        changed
    }

    pub fn open(
        &mut self,
        snapshot: &EditorPanelSnapshot,
        menus: &[WindowMenu],
        dock_frame: Option<&DockFrame>,
        authoring: &EditorAuthoring,
    ) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.focus_attempts = 2;
        self.scroll_to = false;
        self.reset_scroll = true;
        self.dirty = true;
        self.catalog = build_catalog(snapshot, menus, dock_frame, authoring);
    }

    pub fn close(&mut self, commands: Option<&mut UiPresentationCommands>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.query.clear();
        self.selected = 0;
        self.focus_attempts = 0;
        self.scroll_to = false;
        self.reset_scroll = false;
        self.dirty = true;
        if let Some(commands) = commands
            && let Some(dialog) = self.dialog.take()
        {
            commands.close_popup(dialog);
        }
    }

    pub fn handle_event(
        &mut self,
        event: &UiActionEvent,
        elements: &Elements,
        mut commands: Option<&mut UiPresentationCommands>,
    ) -> Option<PaletteEvent> {
        if !self.open {
            return None;
        }
        let id = event.authored_id();
        if id == "command-palette-dialog" && event.what() == (UiEventId::Popup, UiEventPhase::End) {
            self.dialog = None;
            self.close(commands.as_deref_mut());
            return Some(PaletteEvent::Consumed);
        }
        if id == "command-palette-input"
            && event.what() == (UiEventId::Input, UiEventPhase::End)
            && event.subject() == UiPropertyId::TEXT.value()
        {
            if let Some(text) = event.text() {
                self.query = text.to_owned();
                self.selected = 0;
                self.reset_scroll = true;
                self.dirty = true;
            }
            return Some(PaletteEvent::Consumed);
        }
        if id == "command-palette-input" && event.what() == (UiEventId::Submit, UiEventPhase::End) {
            if let Some(target) = self.take_selected(commands.as_deref_mut()) {
                return Some(PaletteEvent::Activate(target));
            }
            return Some(PaletteEvent::Consumed);
        }
        if let Some(UiActionPayloadData::Command(cmd)) = event.payload()
            && event.what() == (UiEventId::Command, UiEventPhase::End)
        {
            if cmd.action == acacia_ui_api::UiActionId::from_name("--command-palette-cancel") {
                self.close(commands.as_deref_mut());
                return Some(PaletteEvent::Consumed);
            }
            if cmd.action == acacia_ui_api::UiActionId::from_name("--command-palette-select")
                && let Some(key) = event.item_text_key()
                && let Some(target) = self.take_by_key(key, commands.as_deref_mut())
            {
                return Some(PaletteEvent::Activate(target));
            }
        }
        if event.what() == (UiEventId::Click, UiEventPhase::End)
            && event
                .action
                .collection_view
                .get()
                .is_some_and(|view| Some(view) == elements.get("command-palette-results"))
            && let Some(key) = event.item_text_key()
            && let Some(target) = self.take_by_key(key, commands)
        {
            return Some(PaletteEvent::Activate(target));
        }
        Some(PaletteEvent::Consumed)
    }

    pub fn handle_keys(
        &mut self,
        presses: &[acacia_window::WindowKeyPress],
        focused: Option<UiElementId>,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<PaletteTarget> {
        if !self.open {
            return None;
        }
        for press in presses {
            match press.control_path.as_str() {
                "Keyboard/ArrowDown" => self.move_selection(1),
                "Keyboard/ArrowUp" => self.move_selection(-1),
                "Keyboard/Enter" if focused != elements.get("command-palette-input") => {
                    if let Some(target) = self.take_selected(Some(commands)) {
                        return Some(target);
                    }
                }
                _ => {}
            }
        }
        None
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        _window: Option<u64>,
        elements: &Elements,
        collections: &mut UiCollectionRows,
        follow_up: &mut FollowUp,
    ) {
        self.dirty = false;
        presentation::text(commands, document, "command-palette-query", &self.query);
        if !self.open {
            if let Some(dialog) = self.dialog.take() {
                commands.close_popup(dialog);
            }
            presentation::flag(commands, document, "command-palette-has-results", false);
            presentation::flag(commands, document, "command-palette-empty", false);
            collections.publish(commands, document, "command-palette-results", Vec::new());
            return;
        }
        if let Some(dialog) = elements.get("command-palette-dialog")
            && self.dialog != Some(dialog)
        {
            commands.open_modal(dialog, None);
            self.dialog = Some(dialog);
        }
        let filtered = self.filtered();
        let has_results = !filtered.is_empty();
        let selected = if has_results {
            self.selected.min(filtered.len() - 1)
        } else {
            0
        };
        presentation::flag(commands, document, "command-palette-has-results", has_results);
        let count = match filtered.len() {
            1 => String::from("1 match"),
            count => format!("{count} matches"),
        };
        presentation::text(commands, document, "command-palette-count", &count);
        presentation::flag(commands, document, "command-palette-empty", !has_results);
        let rows: Vec<_> = filtered
            .iter()
            .enumerate()
            .map(|(index, item)| {
                UiCollectionRow::new(&item.key)
                    .text("palette-state", if index == selected { "selected" } else { "" })
                    .text("palette-icon", item.icon)
                    .text("palette-label", &item.label)
                    .text("palette-category", item.category)
                    .flag("palette-has-shortcut", !item.shortcut.is_empty())
                    .text("palette-shortcut", &item.shortcut)
            })
            .collect();
        let _ = filtered;
        self.selected = selected;
        collections.publish(commands, document, "command-palette-results", rows);
        if let Some(list) = elements.get("command-palette-results") {
            if std::mem::take(&mut self.reset_scroll) {
                commands.set_scroll_offset(list, [0.0, 0.0]);
            } else if std::mem::take(&mut self.scroll_to) {
                let top = self.selected as f32 * ROW_HEIGHT;
                let bottom = top + ROW_HEIGHT;
                let [scroll_y, height] = self.viewport.unwrap_or([0.0, 320.0]);
                if top < scroll_y {
                    commands.set_scroll_offset(list, [0.0, top]);
                } else if height > 0.0 && bottom > scroll_y + height {
                    commands.set_scroll_offset(list, [0.0, (bottom - height).max(0.0)]);
                }
            }
        }
        if self.focus_attempts > 0
            && let Some(input) = elements.get("command-palette-input")
        {
            commands.focus(input);
            self.focus_attempts -= 1;
            if self.focus_attempts > 0 {
                follow_up.request(commands, "command palette input takes focus once open");
            }
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.filtered().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(len - 1) as isize;
        let next = (current + delta).rem_euclid(len as isize) as usize;
        if next != self.selected {
            self.selected = next;
            self.scroll_to = true;
            self.dirty = true;
        }
    }

    fn take_selected(&mut self, commands: Option<&mut UiPresentationCommands>) -> Option<PaletteTarget> {
        let target = self.filtered().get(self.selected).map(|item| item.target.clone())?;
        self.close(commands);
        Some(target)
    }

    fn take_by_key(&mut self, key: &str, commands: Option<&mut UiPresentationCommands>) -> Option<PaletteTarget> {
        let target = self
            .catalog
            .iter()
            .find(|item| item.key == key)
            .map(|item| item.target.clone())?;
        self.close(commands);
        Some(target)
    }

    fn filtered(&self) -> Vec<&PaletteItem> {
        let query = self.query.trim().to_ascii_lowercase();
        if query.is_empty() {
            let mut out = Vec::with_capacity(MAX_RESULTS);
            let mut nodes = 0usize;
            let mut assets = 0usize;
            for item in &self.catalog {
                if out.len() >= MAX_RESULTS {
                    break;
                }
                match item.target {
                    PaletteTarget::Node(_) => {
                        if nodes >= MAX_DEFAULT_PER_DYNAMIC_KIND {
                            continue;
                        }
                        nodes += 1;
                    }
                    PaletteTarget::Asset(_) => {
                        if assets >= MAX_DEFAULT_PER_DYNAMIC_KIND {
                            continue;
                        }
                        assets += 1;
                    }
                    PaletteTarget::Command(_) | PaletteTarget::Panel(_) => {}
                }
                out.push(item);
            }
            return out;
        }
        let mut ranked: Vec<(u8, usize, &PaletteItem)> = self
            .catalog
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match_rank(item, &query).map(|rank| (rank, index, item)))
            .collect();
        ranked.sort_by_key(|(rank, index, _)| (*rank, *index));
        ranked.into_iter().take(MAX_RESULTS).map(|(_, _, item)| item).collect()
    }
}

fn match_rank(item: &PaletteItem, query: &str) -> Option<u8> {
    if item.label_lower.starts_with(query) {
        return Some(0);
    }
    if item
        .label_lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| !word.is_empty() && word.starts_with(query))
    {
        return Some(1);
    }
    if item.label_lower.contains(query) {
        return Some(2);
    }
    if item.category.to_ascii_lowercase().contains(query) {
        return Some(3);
    }
    None
}

fn build_catalog(
    snapshot: &EditorPanelSnapshot,
    menus: &[WindowMenu],
    dock_frame: Option<&DockFrame>,
    authoring: &EditorAuthoring,
) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    let mut seen_commands = BTreeSet::new();
    for menu in menus {
        if menu.id == "project-switcher-menu" {
            continue;
        }
        collect_menu_commands(menu, &mut seen_commands, &mut items);
    }
    let mut seen_panels = BTreeSet::new();
    if let Some(frame) = dock_frame {
        for entry in &frame.menu {
            if seen_panels.insert(entry.id.clone()) {
                items.push(PaletteItem {
                    key: format!("panel:{}", entry.id),
                    label: entry.title.clone(),
                    label_lower: entry.title.to_ascii_lowercase(),
                    category: "Panel",
                    icon: "palette-icon-panel",
                    shortcut: String::new(),
                    target: PaletteTarget::Panel(entry.id.clone()),
                });
            }
        }
    } else {
        for spec in acacia_editor::panels::PANELS {
            let id = spec.id.to_owned();
            if seen_panels.insert(id.clone()) {
                items.push(PaletteItem {
                    key: format!("panel:{id}"),
                    label: spec.title.to_owned(),
                    label_lower: spec.title.to_ascii_lowercase(),
                    category: "Panel",
                    icon: "palette-icon-panel",
                    shortcut: String::new(),
                    target: PaletteTarget::Panel(id),
                });
            }
        }
    }
    for window in &authoring.declarations.windows {
        if seen_panels.insert(window.id.clone()) {
            items.push(PaletteItem {
                key: format!("panel:{}", window.id),
                label: window.id.clone(),
                label_lower: window.id.to_ascii_lowercase(),
                category: "Panel",
                icon: "palette-icon-panel",
                shortcut: String::new(),
                target: PaletteTarget::Panel(window.id.clone()),
            });
        }
    }
    let nodes = snapshot.play_nodes.as_deref().unwrap_or(&snapshot.nodes);
    for index in acacia_editor::presentation::hierarchy::preorder_indices(nodes) {
        let node = &nodes[index];
        items.push(PaletteItem {
            key: format!("node:{}", node.id),
            label_lower: node.name.to_ascii_lowercase(),
            label: node.name.clone(),
            category: "World Node",
            icon: "palette-icon-node",
            shortcut: String::new(),
            target: PaletteTarget::Node(node.id.clone()),
        });
    }
    for asset in &snapshot.assets {
        let label = if asset.name.is_empty() {
            asset.path.clone()
        } else {
            asset.name.clone()
        };
        items.push(PaletteItem {
            key: format!("asset:{}", asset.id),
            label_lower: label.to_ascii_lowercase(),
            label,
            category: "Asset",
            icon: "palette-icon-asset",
            shortcut: String::new(),
            target: PaletteTarget::Asset(asset.id.clone()),
        });
    }
    items
}

fn collect_menu_commands(menu: &WindowMenu, seen: &mut BTreeSet<String>, out: &mut Vec<PaletteItem>) {
    for entry in &menu.entries {
        match entry {
            WindowMenuEntry::Item(item) => {
                if !item.enabled_for(false)
                    || item.id == "command-palette"
                    || item.id.starts_with("panel:")
                    || item.id.starts_with("recent:")
                    || !seen.insert(item.id.clone())
                {
                    continue;
                }
                let shortcut = item
                    .shortcut
                    .as_ref()
                    .map(crate::menus::shortcut_text)
                    .unwrap_or_default();
                out.push(PaletteItem {
                    key: format!("cmd:{}", item.id),
                    label: item.label.clone(),
                    label_lower: item.label.to_ascii_lowercase(),
                    category: "Command",
                    icon: "palette-icon-command",
                    shortcut,
                    target: PaletteTarget::Command(item.id.clone()),
                });
            }
            WindowMenuEntry::Menu(submenu) => collect_menu_commands(submenu, seen, out),
            WindowMenuEntry::Separator | WindowMenuEntry::System(_) => {}
        }
    }
}

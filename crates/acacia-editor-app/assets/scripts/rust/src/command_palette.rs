use std::collections::BTreeSet;

use acacia_core::Entity;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_ui_api::{UIEvent, UIPropertyId};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};
use acacia_ui_mount::engine::element_layout_rect;
use acacia_window::{WindowMenu, WindowMenuEntry};

use crate::{
    authoring::EditorAuthoring,
    dock::DockFrame,
    follow_up::FollowUp,
    presentation::{self, shown},
    ui_event,
};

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
    dialog: Option<Entity>,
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

    pub fn observe(&mut self, doc: &Document<'_>) -> bool {
        if !self.open {
            self.viewport = None;
            return false;
        }
        let next = doc
            .get_element_by_id("command-palette-results")
            .filter(|el| el.check_visibility(shown()))
            .and_then(|el| element_layout_rect(&el).map(|rect| [el.scroll_offset().y, rect.height]));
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

    pub fn close(&mut self, doc: Option<&Document<'_>>) {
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
        if let Some(doc) = doc
            && let Some(dialog_entity) = self.dialog.take()
            && let Some(dialog) = doc.get_element(dialog_entity)
        {
            let _ = dialog.close();
        }
    }

    pub fn handle_event(&mut self, event: &UIEvent, doc: &Document<'_>) -> Option<PaletteEvent> {
        if !self.open {
            return None;
        }
        let id = event.authored_id();
        if id == "command-palette-dialog" && ui_event::is_popup_close(event) {
            self.dialog = None;
            self.close(Some(doc));
            return Some(PaletteEvent::Consumed);
        }
        if id == "command-palette-input"
            && event.event_type() == "input"
            && event.subject() == UIPropertyId::TEXT.value()
        {
            if let Some(text) = ui_event::text(event) {
                self.query = text.to_owned();
                self.selected = 0;
                self.reset_scroll = true;
                self.dirty = true;
            }
            return Some(PaletteEvent::Consumed);
        }
        if id == "command-palette-input" && event.event_type() == "submit" {
            if let Some(target) = self.take_selected(Some(doc)) {
                return Some(PaletteEvent::Activate(target));
            }
            return Some(PaletteEvent::Consumed);
        }
        if let Some(cmd) = event.as_command()
            && event.event_type() == "command"
        {
            if cmd.command == acacia_ui_api::UIActionId::from_name("--command-palette-cancel") {
                self.close(Some(doc));
                return Some(PaletteEvent::Consumed);
            }
            if cmd.command == acacia_ui_api::UIActionId::from_name("--command-palette-select")
                && let Some(key) = ui_event::item_text_key(event)
                && let Some(target) = self.take_by_key(key, Some(doc))
            {
                return Some(PaletteEvent::Activate(target));
            }
        }
        if event.event_type() == "click"
            && event
                .collection_view()
                .is_some_and(|view| Some(view) == doc.get_element_by_id("command-palette-results").map(|e| e.entity()))
            && let Some(key) = ui_event::item_text_key(event)
            && let Some(target) = self.take_by_key(key, Some(doc))
        {
            return Some(PaletteEvent::Activate(target));
        }
        Some(PaletteEvent::Consumed)
    }

    pub fn handle_keys(
        &mut self,
        presses: &[acacia_window::WindowKeyPress],
        focused: Option<Entity>,
        doc: &Document<'_>,
    ) -> Option<PaletteTarget> {
        if !self.open {
            return None;
        }
        let input = doc.get_element_by_id("command-palette-input").map(|el| el.entity());
        for press in presses {
            match press.control_path.as_str() {
                "Keyboard/ArrowDown" => self.move_selection(1),
                "Keyboard/ArrowUp" => self.move_selection(-1),
                "Keyboard/Enter" if focused != input => {
                    if let Some(target) = self.take_selected(Some(doc)) {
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
        doc: &Document<'_>,
        _window: Option<u64>,
        collections: &mut UICollectionRows,
        follow_up: &mut FollowUp,
    ) {
        self.dirty = false;
        presentation::text(doc, "command-palette-query", &self.query);
        if !self.open {
            if let Some(dialog_entity) = self.dialog.take()
                && let Some(dialog) = doc.get_element(dialog_entity)
            {
                let _ = dialog.close();
            }
            presentation::flag(doc, "command-palette-has-results", false);
            presentation::flag(doc, "command-palette-empty", false);
            collections.publish(doc, "command-palette-results", Vec::new());
            return;
        }
        if let Some(dialog) = doc.get_element_by_id("command-palette-dialog")
            && self.dialog != Some(dialog.entity())
        {
            let _ = dialog.show_modal();
            self.dialog = Some(dialog.entity());
        }
        let filtered = self.filtered();
        let has_results = !filtered.is_empty();
        let selected = if has_results {
            self.selected.min(filtered.len() - 1)
        } else {
            0
        };
        presentation::flag(doc, "command-palette-has-results", has_results);
        let count = match filtered.len() {
            1 => String::from("1 match"),
            count => format!("{count} matches"),
        };
        presentation::text(doc, "command-palette-count", &count);
        presentation::flag(doc, "command-palette-empty", !has_results);
        let rows: Vec<_> = filtered
            .iter()
            .enumerate()
            .map(|(index, item)| {
                UICollectionRow::new(&item.key)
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
        collections.publish(doc, "command-palette-results", rows);
        if let Some(list) = doc.get_element_by_id("command-palette-results") {
            if std::mem::take(&mut self.reset_scroll) {
                let _ = list.set_scroll_offset([0.0, 0.0].into());
            } else if std::mem::take(&mut self.scroll_to) {
                let top = self.selected as f32 * ROW_HEIGHT;
                let bottom = top + ROW_HEIGHT;
                let [scroll_y, height] = self.viewport.unwrap_or([0.0, 320.0]);
                if top < scroll_y {
                    let _ = list.set_scroll_offset([0.0, top].into());
                } else if height > 0.0 && bottom > scroll_y + height {
                    let _ = list.set_scroll_offset([0.0, (bottom - height).max(0.0)].into());
                }
            }
        }
        if self.focus_attempts > 0
            && let Some(input) = doc.get_element_by_id("command-palette-input")
        {
            let _ = input.focus();
            self.focus_attempts -= 1;
            if self.focus_attempts > 0 {
                follow_up.request(doc, "command palette input takes focus once open");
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

    fn take_selected(&mut self, doc: Option<&Document<'_>>) -> Option<PaletteTarget> {
        let target = self.filtered().get(self.selected).map(|item| item.target.clone())?;
        self.close(doc);
        Some(target)
    }

    fn take_by_key(&mut self, key: &str, doc: Option<&Document<'_>>) -> Option<PaletteTarget> {
        let target = self
            .catalog
            .iter()
            .find(|item| item.key == key)
            .map(|item| item.target.clone())?;
        self.close(doc);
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
    let mut menu_commands = BTreeSet::new();
    for menu in menus {
        if menu.id == "project-switcher-menu" {
            continue;
        }
        collect_menu_commands(menu, &mut seen_commands, &mut menu_commands, &mut items);
    }
    for entry in &authoring.declarations.commands {
        if !entry.enabled || entry.unavailable.is_some() {
            continue;
        }
        if authoring
            .declarations
            .menus
            .iter()
            .chain(&authoring.declarations.asset_menus)
            .any(|menu_entry| menu_entry.command_id == entry.command_id)
            || authoring
                .declarations
                .nodes
                .iter()
                .any(|node| node.command_id.as_deref() == Some(entry.command_id.as_str()))
        {
            continue;
        }
        let id = format!("managed:{}", entry.command_id);
        if menu_commands.contains(&id) || !seen_commands.insert(id.clone()) {
            continue;
        }
        let label = if entry.title.trim().is_empty() {
            entry.command_id.clone()
        } else {
            entry.title.clone()
        };
        let shortcut = entry
            .shortcut
            .as_ref()
            .map(|chord| crate::menus::shortcut_text(&crate::menus::model::shortcut(chord)))
            .unwrap_or_default();
        items.push(PaletteItem {
            key: format!("cmd:{id}"),
            label_lower: label.to_ascii_lowercase(),
            label,
            category: "Command",
            icon: "palette-icon-command",
            shortcut,
            target: PaletteTarget::Command(id),
        });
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
            let label = if window.title.trim().is_empty() {
                window.id.clone()
            } else {
                window.title.clone()
            };
            items.push(PaletteItem {
                key: format!("panel:{}", window.id),
                label_lower: label.to_ascii_lowercase(),
                label,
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

fn collect_menu_commands(
    menu: &WindowMenu,
    seen: &mut BTreeSet<String>,
    menu_commands: &mut BTreeSet<String>,
    out: &mut Vec<PaletteItem>,
) {
    for entry in &menu.entries {
        match entry {
            WindowMenuEntry::Item(item) => {
                menu_commands.insert(item.id.clone());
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
            WindowMenuEntry::Menu(submenu) => collect_menu_commands(submenu, seen, menu_commands, out),
            WindowMenuEntry::Separator | WindowMenuEntry::System(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor_host::managed_editor::{
        ShortcutChord,
        presentation::{ManagedMenuEntry, NodeCreateMenuEntry, RegisteredWindowView},
    };
    use acacia_window::WindowMenuItem;

    #[test]
    fn build_catalog_includes_non_menu_commands_and_skips_menu_or_disabled_ones() {
        let mut authoring = EditorAuthoring::default();
        authoring.declarations.commands.push(ManagedMenuEntry {
            title: "Ping World".into(),
            command_id: "studio.ping".into(),
            unavailable: None,
            enabled: true,
            shortcut: Some(ShortcutChord::parse("F9").unwrap()),
            extensions: Vec::new(),
        });
        authoring.declarations.commands.push(ManagedMenuEntry {
            title: "Unavailable Command".into(),
            command_id: "studio.missing".into(),
            unavailable: Some("missing handler".into()),
            enabled: true,
            shortcut: None,
            extensions: Vec::new(),
        });
        authoring.declarations.commands.push(ManagedMenuEntry {
            title: "Disabled Command".into(),
            command_id: "studio.disabled".into(),
            unavailable: None,
            enabled: false,
            shortcut: None,
            extensions: Vec::new(),
        });
        authoring.declarations.commands.push(ManagedMenuEntry {
            title: "Inspect Model".into(),
            command_id: "menu:Assets/Inspect Model".into(),
            unavailable: None,
            enabled: true,
            shortcut: None,
            extensions: Vec::new(),
        });
        authoring.declarations.asset_menus.push(ManagedMenuEntry {
            title: "Assets/Inspect Model".into(),
            command_id: "menu:Assets/Inspect Model".into(),
            unavailable: None,
            enabled: true,
            shortcut: None,
            extensions: vec![".glb".into()],
        });
        authoring.declarations.commands.push(ManagedMenuEntry {
            title: "Spawn Node".into(),
            command_id: "menu:Create/Spawner".into(),
            unavailable: None,
            enabled: true,
            shortcut: None,
            extensions: Vec::new(),
        });
        authoring.declarations.nodes.push(NodeCreateMenuEntry {
            id: "menu:Create/Spawner".into(),
            title: "Spawner".into(),
            dimension: "General".into(),
            command_id: Some("menu:Create/Spawner".into()),
            enabled: true,
        });

        let menus = vec![WindowMenu::new(
            "menu-assets",
            "Assets",
            vec![WindowMenuEntry::Item(WindowMenuItem::new(
                "managed:menu:Assets/Inspect Model",
                "Inspect Model",
                false,
            ))],
        )];

        crate::initialize_editor_registry();
        let snapshot = acacia_editor::session::EditorSession::new().snapshot();
        let catalog = build_catalog(&snapshot, &menus, None, &authoring);
        let ping = catalog
            .iter()
            .find(|item| item.target == PaletteTarget::Command("managed:studio.ping".into()))
            .expect("non-menu command appears");
        assert_eq!(ping.label, "Ping World");
        assert_eq!(ping.shortcut, "F9");
        assert!(!catalog.iter().any(|item| matches!(
            &item.target,
            PaletteTarget::Command(id)
                if id == "managed:studio.missing"
                    || id == "managed:studio.disabled"
                    || id == "managed:menu:Assets/Inspect Model"
                    || id == "managed:menu:Create/Spawner"
        )));
    }

    #[test]
    fn build_catalog_uses_declared_window_title_and_falls_back_to_id() {
        let mut authoring = EditorAuthoring::default();
        authoring.declarations.windows.push(RegisteredWindowView {
            id: "studio.tool".into(),
            declaration_id: "studio.tool".into(),
            title: "Studio Tool".into(),
            ..Default::default()
        });
        authoring.declarations.windows.push(RegisteredWindowView {
            id: "studio.untitled".into(),
            declaration_id: "studio.untitled".into(),
            title: "   ".into(),
            ..Default::default()
        });

        crate::initialize_editor_registry();
        let snapshot = acacia_editor::session::EditorSession::new().snapshot();
        let catalog = build_catalog(&snapshot, &[], None, &authoring);
        let titled = catalog
            .iter()
            .find(|item| item.target == PaletteTarget::Panel("studio.tool".into()))
            .expect("titled window present");
        assert_eq!(titled.label, "Studio Tool");
        let untitled = catalog
            .iter()
            .find(|item| item.target == PaletteTarget::Panel("studio.untitled".into()))
            .expect("untitled window present");
        assert_eq!(untitled.label, "studio.untitled");
    }
}

use std::collections::BTreeMap;

use acacia_ecs::Resource;

use crate::{WindowId, WindowInputFrame};

mod context;
pub use context::{WindowContextMenuId, WindowContextMenuRequest, WindowContextMenuResult};

/// An application command shortcut, using the window input control names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowShortcut {
    /// A key such as `Keyboard/N`, `Keyboard/F2`, or `Keyboard/Comma`.
    pub key: String,
    /// Command on macOS; Control on other desktop platforms.
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

impl WindowShortcut {
    pub fn new(key: impl Into<String>, primary: bool, shift: bool) -> Self {
        Self {
            key: key.into(),
            primary,
            shift,
            alt: false,
        }
    }

    pub fn matches(&self, input: &WindowInputFrame, macos: bool) -> bool {
        input.key_transitions().iter().any(|edge| {
            let modifiers = edge.modifiers;
            let (primary, other) = if macos {
                (modifiers.meta, modifiers.control)
            } else {
                (modifiers.control, modifiers.meta)
            };
            edge.pressed
                && edge.control_path == self.key
                && !other
                && self.primary == primary
                && self.shift == modifiers.shift
                && self.alt == modifiers.alt
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMenuItem {
    /// Stable command identity within this window's menu tree.
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub shortcut: Option<WindowShortcut>,
    /// False for commands whose keys belong to the focused text field.
    pub allow_in_text: bool,
}

impl WindowMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>, enabled: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled,
            checked: None,
            shortcut: None,
            allow_in_text: true,
        }
    }

    pub fn enabled_for(&self, text_focused: bool) -> bool {
        self.enabled && (self.allow_in_text || !text_focused)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowMenuEntry {
    Menu(WindowMenu),
    Item(WindowMenuItem),
    /// Actions owned by the operating system's native application menu.
    System(WindowSystemMenuItem),
    Separator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSystemMenuItem {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMenu {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub entries: Vec<WindowMenuEntry>,
}

impl WindowMenu {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        entries: Vec<WindowMenuEntry>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
            entries,
        }
    }

    pub fn item(&self, id: &str) -> Option<&WindowMenuItem> {
        if !self.enabled {
            return None;
        }
        self.entries.iter().find_map(|entry| match entry {
            WindowMenuEntry::Item(item) if item.id == id => Some(item),
            WindowMenuEntry::Menu(menu) => menu.item(id),
            _ => None,
        })
    }

    fn shortcut(&self, input: &WindowInputFrame, text_focused: bool, macos: bool) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        self.entries.iter().find_map(|entry| match entry {
            WindowMenuEntry::Item(item)
                if item.enabled_for(text_focused)
                    && item
                        .shortcut
                        .as_ref()
                        .is_some_and(|shortcut| shortcut.matches(input, macos)) =>
            {
                Some(item.id.as_str())
            }
            WindowMenuEntry::Menu(menu) => menu.shortcut(input, text_focused, macos),
            _ => None,
        })
    }
}

/// One authored menu tree per window. Both native menus and UI menu controls
/// activate this exchange, so disabled commands and originating windows agree.
#[derive(Debug, Default)]
pub struct WindowMenus {
    native: bool,
    menus: BTreeMap<WindowId, Vec<WindowMenu>>,
    actions: BTreeMap<WindowId, Vec<String>>,
    contexts: context::ContextMenus,
}
impl Resource for WindowMenus {}

impl WindowMenus {
    pub fn native(&self) -> bool {
        self.native
    }
    pub fn set_native(&mut self, native: bool) {
        self.native = native;
    }
    pub fn set(&mut self, window: WindowId, menus: Vec<WindowMenu>) {
        self.menus.insert(window, menus);
    }
    pub fn get(&self, window: WindowId) -> &[WindowMenu] {
        self.menus
            .get(&window)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn remove(&mut self, window: WindowId) {
        self.menus.remove(&window);
        self.actions.remove(&window);
        self.contexts.remove(window);
    }
    pub fn activate(&mut self, window: WindowId, id: &str, text_focused: bool) -> bool {
        if !self
            .get(window)
            .iter()
            .find_map(|menu| menu.item(id))
            .is_some_and(|item| item.enabled_for(text_focused))
        {
            return false;
        }
        self.actions.entry(window).or_default().push(id.to_owned());
        true
    }
    pub fn route_shortcut(
        &mut self,
        input: &WindowInputFrame,
        text_focused: bool,
        macos: bool,
    ) -> bool {
        if !input.focused() {
            return false;
        }
        let Some(id) = self
            .get(input.window())
            .iter()
            .find_map(|menu| menu.shortcut(input, text_focused, macos))
            .map(str::to_owned)
        else {
            return false;
        };
        self.activate(input.window(), &id, text_focused)
    }
    pub fn take_actions(&mut self, window: WindowId) -> Vec<String> {
        self.actions.remove(&window).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "tests/menu/mod.rs"]
mod tests;

use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionId, UiActionKind, UiActionPayloadData, UiDocumentInstanceId};
use acacia_window::{WindowMenu, WindowMenuEntry};

use crate::{elements::Elements, presentation};

pub(crate) mod assets;
pub mod model;
pub(crate) mod nodes;

#[derive(Clone, Default)]
pub struct Menus {
    root: Option<&'static str>,
    activated: Option<(String, bool)>,
    text_owner: bool,
    pressed_open_menu: Option<&'static str>,
}

impl Menus {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
        text_focused: bool,
    ) -> bool {
        if event.kind() == UiActionKind::PointerDown {
            self.pressed_open_menu = self
                .root
                .filter(|group| event.authored_id() == format!("{group}-open"));
        }
        if matches!(
            event.kind(),
            UiActionKind::PointerCancel | UiActionKind::PointerExit
        ) {
            self.pressed_open_menu = None;
        }
        if event.kind() == UiActionKind::PopupClosed {
            if self
                .root
                .is_some_and(|root| elements.get(root) == Some(event.source()))
            {
                self.root = None;
            }
            return false;
        }
        let clicked = matches!(event.payload(), Some(UiActionPayloadData::Command(_)));
        let hovered = event.kind() == UiActionKind::PointerEnter;
        let top = model::GROUPS.iter().find_map(|(_, group)| {
            let opener = format!("{group}-open");
            ((clicked && matches!(event.payload(), Some(UiActionPayloadData::Command(command)) if command.action == UiActionId::from_name(&opener)))
                || (hovered && self.root.is_some() && event.authored_id() == opener)).then_some(*group)
        });
        if let Some(group) = top {
            // Click-away closes at pointer down, before a button emits its
            // command on release. Preserve that press so it cannot reopen the
            // menu it just dismissed.
            if clicked && self.pressed_open_menu.take() == Some(group) {
                return true;
            }
            if clicked && self.root == Some(group) {
                if let Some(popup) = elements.get(group) {
                    commands.close_popup(popup);
                }
                self.root = None;
                return true;
            }
            if self.root == Some(group) {
                return true;
            }
            if self.root.is_none() {
                self.text_owner = text_focused;
            }
            if let Some(old) = self.root.and_then(|root| elements.get(root)) {
                commands.close_popup(old);
            }
            self.root = Some(group);
            if let Some(popup) = elements.get(group) {
                commands.declare_access(event.source());
                commands.open_popup(popup, Some(event.source()));
            }
            return true;
        }
        if event.authored_id() != "menu-command"
            || !event.action.collection_view.get().is_some_and(|view| {
                model::GROUPS
                    .iter()
                    .any(|(_, group)| elements.get(group) == Some(view))
            })
        {
            return false;
        }
        let Some(key) = event.item_text_key() else {
            return false;
        };
        if let Some(group) = key.strip_prefix("submenu:").and_then(|id| {
            model::GROUPS
                .iter()
                .find(|(_, group)| *group == id)
                .map(|(_, group)| *group)
        }) {
            if clicked || hovered {
                if let Some(popup) = elements.get(group) {
                    commands.declare_access(event.source());
                    commands.open_popup(popup, Some(event.source()));
                }
            }
        } else if clicked {
            self.activated = Some((key.to_owned(), self.text_owner));
            if let Some(root) = self.root.take().and_then(|root| elements.get(root)) {
                commands.close_popup(root);
            }
        }
        clicked || hovered
    }

    pub fn take_action(&mut self) -> Option<(String, bool)> {
        self.activated.take()
    }

    pub fn text_focused(&self, current: bool) -> bool {
        if self.root.is_some() {
            self.text_owner
        } else {
            current
        }
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        menus: &[WindowMenu],
        menu_bar: bool,
        text_focused: bool,
        rows: &mut UiCollectionRows,
    ) {
        presentation::flag(commands, document, "authored-menu-bar", menu_bar);
        presentation::flag(
            commands,
            document,
            "managed-menu-visible",
            find(menus, "menu-managed").is_some(),
        );
        for (title, group) in model::GROUPS {
            presentation::text(commands, document, group, title);
            let records = find(menus, group)
                .map(|menu| {
                    menu.entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| !matches!(entry, WindowMenuEntry::System(_)))
                        .map(|(index, entry)| row(index, entry, self.text_focused(text_focused)))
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

pub(crate) fn row(index: usize, entry: &WindowMenuEntry, text_focused: bool) -> UiCollectionRow {
    let (key, label, enabled, checked, shortcut, submenu, separator) = match entry {
        WindowMenuEntry::Item(item) => {
            let shortcut = item
                .shortcut
                .as_ref()
                .map(|shortcut| {
                    format!(
                        "{}{}{}{}",
                        if shortcut.primary {
                            if cfg!(target_os = "macos") {
                                "Cmd+"
                            } else {
                                "Ctrl+"
                            }
                        } else {
                            ""
                        },
                        if shortcut.shift { "Shift+" } else { "" },
                        if shortcut.alt { "Alt+" } else { "" },
                        shortcut
                            .key
                            .strip_prefix("Keyboard/")
                            .unwrap_or(&shortcut.key)
                    )
                })
                .unwrap_or_default();
            (
                item.id.clone(),
                item.label.as_str(),
                item.enabled_for(text_focused),
                item.checked == Some(true),
                shortcut,
                false,
                false,
            )
        }
        WindowMenuEntry::Menu(menu) => (
            format!("submenu:{}", menu.id),
            menu.label.as_str(),
            menu.enabled,
            false,
            String::new(),
            true,
            false,
        ),
        WindowMenuEntry::System(_) => unreachable!("system menu items are native only"),
        WindowMenuEntry::Separator => (
            format!("separator:{index}"),
            "",
            false,
            false,
            String::new(),
            false,
            true,
        ),
    };
    UiCollectionRow::new(key)
        .text("label", label)
        .flag("enabled", enabled)
        .text("check", if checked { "✓" } else { "" })
        .text("shortcut", shortcut)
        .text("arrow", if submenu { ">" } else { "" })
        .flag("separator", separator)
        .flag("item", !separator)
}

//! The keys of an open menu, as Slint's `PopupMenuImpl` takes them.

use acacia_ui_mount::dom::Document;
use acacia_window::WindowKeyPress;

use super::{Menus, Row, lookup, rows::step};

impl Menus {
    /// The keys of `PopupMenuImpl`, which the popup holding focus takes. Any
    /// key stops its submenu timer, and Escape is the engine's to handle.
    pub(super) fn keys(&mut self, presses: &[WindowKeyPress], doc: &Document<'_>) -> bool {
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
                    let entries = lookup(&self.model, &self.context, group).map_or(&[][..], |menu| &menu.entries);
                    if entries.is_empty() {
                        continue;
                    }
                    self.levels[level].current = Some(step(entries, current, path == "Keyboard/ArrowUp"));
                }
                "Keyboard/Enter" => {
                    let Some(row) = chosen else {
                        continue;
                    };
                    self.activate(level, row, None, doc);
                }
                "Keyboard/ArrowRight" => {
                    let Some(Row::Menu(child)) = chosen else {
                        continue;
                    };
                    self.submenu(level, child, None, doc);
                }
                // Left closes a submenu. Slint's closes a bar menu too, which
                // `menus.slint` marks as a TODO: "should close only if this
                // menu is a sub menu".
                "Keyboard/ArrowLeft" if level > 0 => self.close_from(level, doc),
                _ => continue,
            }
            changed = true;
        }
        changed
    }
}

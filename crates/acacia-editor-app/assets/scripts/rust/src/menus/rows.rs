//! The rows of a menu: their keys, how they publish, and how the arrow keys
//! step over them.

use acacia_ui::script::UiCollectionRow;
use acacia_window::{WindowMenu, WindowMenuEntry};

/// The row Slint's arrow keys move to from `current`: they wrap, and step
/// over a separator.
pub(super) fn step(entries: &[WindowMenuEntry], current: Option<usize>, up: bool) -> usize {
    let last = entries.len() as i64 - 1;
    let at = current.map_or(-1, |index| index as i64);
    let separator = |index: i64| {
        matches!(
            entries.get(index as usize),
            Some(WindowMenuEntry::Separator | WindowMenuEntry::System(_))
        )
    };
    let next = if up {
        if at < 1 {
            last
        } else if separator(at - 1) {
            at - 2
        } else {
            at - 1
        }
    } else if at >= last {
        0
    } else if separator(at + 1) {
        at + 2
    } else {
        at + 1
    };
    next.clamp(0, last.max(0)) as usize
}

pub(super) fn entry_key(index: usize, entry: &WindowMenuEntry) -> String {
    match entry {
        WindowMenuEntry::Item(item) => item.id.clone(),
        WindowMenuEntry::Menu(menu) => format!("submenu:{}", menu.id),
        _ => format!("separator:{index}"),
    }
}

/// The rows of `menu`, the one at `current` highlighted.
pub(super) fn records(
    menu: Option<&WindowMenu>,
    current: Option<usize>,
    text_focused: bool,
) -> Vec<UiCollectionRow> {
    let Some(menu) = menu else {
        return Vec::new();
    };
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
}

fn row_with(
    index: usize,
    entry: &WindowMenuEntry,
    text_focused: bool,
    class: &str,
) -> UiCollectionRow {
    let (label, enabled, checked, shortcut) = match entry {
        WindowMenuEntry::Item(item) => {
            let shortcut = item
                .shortcut
                .as_ref()
                .map(|shortcut| {
                    let key = shortcut
                        .key
                        .strip_prefix("Keyboard/")
                        .unwrap_or(&shortcut.key);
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
                        key_label(key)
                    )
                })
                .unwrap_or_default();
            (
                item.label.as_str(),
                item.enabled_for(text_focused),
                item.checked == Some(true),
                shortcut,
            )
        }
        WindowMenuEntry::Menu(menu) => (menu.label.as_str(), menu.enabled, false, String::new()),
        WindowMenuEntry::System(_) => unreachable!("system menu items are native only"),
        WindowMenuEntry::Separator => ("", false, false, String::new()),
    };
    let separator = matches!(entry, WindowMenuEntry::Separator);
    UiCollectionRow::new(entry_key(index, entry))
        .text("label", label)
        .flag("enabled", enabled)
        .flag("checked", checked)
        .text("shortcut", shortcut)
        .flag("submenu", matches!(entry, WindowMenuEntry::Menu(_)))
        .flag("separator", separator)
        .flag("item", !separator)
        .text("class", class)
}

/// How a shortcut's key reads on a menu row: a letter, a digit or a
/// punctuation key as the character it types, any other key by its name.
fn key_label(key: &str) -> &str {
    match key {
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        key => key
            .strip_prefix("Key")
            .or_else(|| key.strip_prefix("Digit"))
            .unwrap_or(key),
    }
}

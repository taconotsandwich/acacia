//! Key labels read from the platform's keyboard layout. A layout renames
//! only the writing-system keys (letters, digits and punctuation), so only
//! those are read; every other key keeps its US label.

use acacia_input_core::key_labels::KeyLabels;
use acacia_input_core::raw::KEY_NAMES;
use winit::keyboard::KeyCode;

use super::input::KEY_CODES;

#[cfg(all(target_os = "linux", any(feature = "x11", feature = "wayland")))]
pub(super) mod linux;
#[cfg(target_os = "macos")]
pub(super) mod macos;

/// The writing-system keys lead [`KEY_NAMES`], up to `Slash`.
const WRITING_SYSTEM_KEYS: usize = 50;

/// The labels `translate` gives the writing-system keys, by key name. A
/// letter prints as its capital, as on a keycap; a key that types nothing
/// printable gets no label.
fn labels_from(mut translate: impl FnMut(KeyCode) -> Option<String>) -> KeyLabels {
    KeyLabels::new(
        KEY_NAMES[..WRITING_SYSTEM_KEYS]
            .iter()
            .zip(&KEY_CODES)
            .filter_map(|(name, code)| {
                let label = printed_label(&translate(*code)?)?;
                Some(((*name).to_owned(), label))
            }),
    )
}

fn printed_label(text: &str) -> Option<String> {
    if text.is_empty() || text.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return None;
    }
    let capital = text.to_uppercase();
    // A capital that is longer than its letter (`ß` to `SS`) is not what
    // the key prints.
    Some(if capital.chars().count() == text.chars().count() {
        capital
    } else {
        text.to_owned()
    })
}

#[cfg(test)]
#[path = "../tests/event_loop/key_labels.rs"]
mod tests;

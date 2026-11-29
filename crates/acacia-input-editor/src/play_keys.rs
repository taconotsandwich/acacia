//! The key names the editor sends a play session are the input package's
//! keyboard controls.

const INPUT_KEYS: fn(&str) -> Result<(), String> = acacia_input::injection::controls::validate_key;

#[cfg(test)]
#[path = "tests/play_keys.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor::session::PlayKeyCheck(INPUT_KEYS));
}

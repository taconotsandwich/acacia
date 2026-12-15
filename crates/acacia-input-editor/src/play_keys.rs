//! The key names the editor sends a play session are the input package's
//! keyboard controls.

fn validate_play_key(key: &str) -> Result<(), acacia_editor::session::PlayKeyError> {
    acacia_input::injection::controls::validate_key(key).map_err(acacia_editor::session::PlayKeyError::new)
}

#[cfg(test)]
#[path = "tests/play_keys.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor::session::PlayKeyCheck(validate_play_key));
}

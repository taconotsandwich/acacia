//! The key names the editor sends a play session are the input package's
//! keyboard controls.

#[linkme::distributed_slice(acacia_editor::session::PLAY_KEY_CHECKS)]
static INPUT_KEYS: fn(&str) -> Result<(), String> = acacia_input::injection::controls::validate_key;

#[cfg(test)]
#[path = "tests/play_keys.rs"]
mod tests;

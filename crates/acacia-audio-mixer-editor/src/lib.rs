#[cfg(feature = "shell")]
pub mod mixer;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    mixer::register(_registry);
}

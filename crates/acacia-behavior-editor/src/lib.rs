#[cfg(feature = "runtime")]
mod inspection;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    inspection::register(_registry);
}

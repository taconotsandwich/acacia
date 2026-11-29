#[cfg(feature = "runtime")]
mod inspection;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    inspection::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(feature = "runtime")]
mod inspection;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    inspection::register(registry);
    #[cfg(feature = "world-view")]
    world_view::register(registry);
}

#![forbid(unsafe_code)]

#[cfg(feature = "world-view")]
mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #![forbid(unsafe_code)]

    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

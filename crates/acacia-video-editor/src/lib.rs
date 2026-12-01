#[cfg(feature = "host")]
mod inspector;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "host")]
mod thumbnails;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_video::video_authoring_fragment);
    #[cfg(feature = "runtime")]
    play::register(_registry);
    #[cfg(feature = "host")]
    inspector::register(_registry);
    #[cfg(feature = "host")]
    thumbnails::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

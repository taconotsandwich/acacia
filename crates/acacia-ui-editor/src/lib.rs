#![forbid(unsafe_code)]
#[cfg(feature = "host")]
pub mod authoring_source;
pub mod designer;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
pub mod live_debugger;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "host")]
pub mod presentation;
#[cfg(feature = "host")]
pub mod project;
#[cfg(feature = "host")]
mod registration;
pub mod routes;
#[cfg(feature = "host")]
pub mod session;
#[cfg(feature = "shell")]
mod shell;
pub mod ui_document;
pub mod ui_style_properties;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    play::register(registry);
    routes::register(registry);
    #[cfg(feature = "host")]
    host::register(registry);
    #[cfg(feature = "host")]
    registration::register(registry);
    #[cfg(feature = "host")]
    presentation::preview::register(registry);
    #[cfg(all(feature = "host", feature = "world-view"))]
    presentation::viewport::register(registry);
    #[cfg(feature = "world-view")]
    world_view::register(registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

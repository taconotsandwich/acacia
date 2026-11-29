#[cfg(feature = "shell")]
mod curve;
#[cfg(feature = "shell")]
pub mod delivery;
#[cfg(feature = "shell")]
pub mod event;
#[cfg(feature = "shell")]
pub mod music;
#[cfg(feature = "shell")]
pub mod sync;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document_templates.rs"]
mod document_template_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    delivery::register(_registry);
    #[cfg(feature = "shell")]
    event::register(_registry);
    #[cfg(feature = "shell")]
    music::register(_registry);
    #[cfg(feature = "shell")]
    sync::register(_registry);
}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_audio_session_editor::register(&mut registry);
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

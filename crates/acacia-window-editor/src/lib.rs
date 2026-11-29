#[cfg(feature = "runtime")]
mod cursor;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "runtime")]
mod text_input;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    play::register(_registry);
}

#[cfg(all(test, feature = "runtime"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

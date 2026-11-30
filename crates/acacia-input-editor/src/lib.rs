#[cfg(feature = "host")]
mod control_schemes;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "host")]
pub mod play_gamepads;
#[cfg(feature = "host")]
pub mod play_key_labels;
#[cfg(feature = "host")]
mod play_keys;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    play::register(_registry);
    #[cfg(feature = "host")]
    control_schemes::register(_registry);
    #[cfg(feature = "host")]
    play_keys::register(_registry);
}

#[cfg(all(test, any(feature = "host", feature = "project-tests")))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

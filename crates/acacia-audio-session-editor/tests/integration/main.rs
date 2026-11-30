extern crate acacia_audio_session_editor;

mod live_play_child;

#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "tweening")]
mod tween_preview;

#[cfg(any(feature = "runtime", feature = "tweening"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_audio_session_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

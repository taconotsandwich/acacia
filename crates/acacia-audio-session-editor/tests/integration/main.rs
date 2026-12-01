extern crate acacia_audio_session_editor;

mod live_play_child;

#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "tweening")]
mod tween_preview;

#[cfg(any(feature = "runtime", feature = "tweening"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_audio_session_editor::register);
}

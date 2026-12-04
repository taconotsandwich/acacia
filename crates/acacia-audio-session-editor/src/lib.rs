#![forbid(unsafe_code)]

mod mailbox;
pub use mailbox::Mailbox;

#[cfg(feature = "shell")]
pub mod catalog;
#[cfg(feature = "shell")]
pub mod document;
#[cfg(feature = "shell")]
pub mod live;
#[cfg(feature = "shell")]
pub mod output;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    document::register(_registry);
    #[cfg(feature = "runtime")]
    play::register(_registry);
    #[cfg(feature = "tweening")]
    tween_preview::register(_registry);
}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}

#[cfg(all(test, feature = "shell"))]
extern crate self as acacia_audio_session_editor;
#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "tests/editor.rs"]
mod tests;

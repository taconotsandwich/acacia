#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod play;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    play::register(_registry);
}

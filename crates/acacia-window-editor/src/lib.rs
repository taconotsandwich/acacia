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

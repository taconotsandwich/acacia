#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "shell")]
pub mod media;
#[cfg(feature = "shell")]
pub mod preview;
#[cfg(feature = "timeline")]
pub mod timeline;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    media::register(_registry);
}

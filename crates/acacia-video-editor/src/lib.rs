#[cfg(feature = "host")]
mod inspector;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "host")]
mod thumbnails;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}

//! What the acacia-animation2d package adds to the World View: its plugin,
//! and the clips the World View's 2D animators play, which a capture waits
//! for.

mod assets;
mod stages;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    stages::register(registry);
}

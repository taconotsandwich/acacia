//! What the acacia-rendering2d package adds to the World View: its plugins
//! and sprite features, the editor's 2D camera, sprite and canvas picking,
//! the sprites' asset status and counters, and the composition a 2D-only
//! player draws with.

mod assets;
mod composition;
mod geometry;
mod guides2d;
mod picking;
mod stages;
mod stats;
mod view;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    composition::register(registry);
    guides2d::register(registry);
    picking::register(registry);
    stages::register(registry);
    stats::register(registry);
    view::register(registry);
}

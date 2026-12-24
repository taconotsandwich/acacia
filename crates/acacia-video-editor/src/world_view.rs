//! The plugin and the project root the acacia-video package adds to the World
//! View's app.

use acacia_app::App;
use acacia_editor_host::world_view::extensions::{WorldViewExtension, WorldViewExtensionProvider};
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;

pub fn add_ui_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoPlugin);
}

const VIDEO_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-video",
    order: 80,
    apply: add_ui_plugin,
});

struct VideoExtension;

impl WorldViewExtension for VideoExtension {
    fn set_project_root(&self, app: &mut App, root: &std::path::Path) {
        if let Some(mut video) = app.world.get_resource_mut::<acacia_video::VideoState>() {
            acacia_video::engine::video_allow_filesystem_root(&mut video, root);
        }
    }
}

const VIDEO: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-video",
    order: 70,
    create: || Box::new(VideoExtension),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(VIDEO_APP);
    registry.add(VIDEO);
}

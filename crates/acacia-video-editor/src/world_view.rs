//! The plugin and the project root the acacia-video package adds to the World
//! View's app.

use acacia_app::App;
use acacia_editor_host::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;

pub fn add_ui_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoPlugin);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static VIDEO_APP: WorldViewStage = WorldViewStage {
    package: "acacia-video",
    order: 80,
    apply: add_ui_plugin,
};

struct VideoExtension;

impl WorldViewExtension for VideoExtension {
    fn set_project_root(&self, app: &mut App, root: &std::path::Path) {
        if let Some(video) = app.world.get_resource_mut::<acacia_video::VideoState>() {
            video.allow_filesystem_root(root);
        }
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static VIDEO: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-video",
    order: 70,
    create: || Box::new(VideoExtension),
};

use acacia_app::App;

#[cfg(test)]
#[path = "../tests/viewport_world/video.rs"]
mod tests;

pub fn add_ui_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoPlugin);
}

#[linkme::distributed_slice(crate::world_view::stages::WORLD_VIEW_APP_STAGES)]
static VIDEO_APP: crate::world_view::stages::WorldViewStage =
    crate::world_view::stages::WorldViewStage {
        package: "acacia-video",
        order: 80,
        apply: add_ui_plugin,
    };

struct VideoExtension;

impl crate::world_view::extensions::WorldViewExtension for VideoExtension {
    fn set_project_root(&self, app: &mut App, root: &std::path::Path) {
        if let Some(video) = app.world.get_resource_mut::<acacia_video::VideoState>() {
            video.allow_filesystem_root(root);
        }
    }
}

#[linkme::distributed_slice(crate::world_view::extensions::WORLD_VIEW_EXTENSIONS)]
static VIDEO: crate::world_view::extensions::WorldViewExtensionProvider =
    crate::world_view::extensions::WorldViewExtensionProvider {
        package: "acacia-video",
        order: 70,
        create: || Box::new(VideoExtension),
    };

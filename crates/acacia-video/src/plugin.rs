//! `VideoPlugin`: registers the video clip loader, playback state, and (with
//! the `ui` feature) the systems that drive `<Video>` UI elements.

use acacia_app::{App, Plugin};
use acacia_loader::AssetServer;

use crate::clip::VideoClipLoader;
use crate::instance::VideoState;
#[cfg(feature = "ui")]
use crate::ui::{UiVideoStreams, VideoUiScratch};

/// Marker resource: the `VideoClipLoader` has been registered with the asset
/// server (guards against double-registration across plugin reinstalls).
struct VideoLoaderRegistered;
impl acacia_ecs::Resource for VideoLoaderRegistered {}

/// Schedule marker so UI systems are registered exactly once.
#[cfg(feature = "ui")]
struct VideoSystemsRegistered;

/// Schedule marker so the in-world system is registered exactly once.
#[cfg(feature = "world")]
struct VideoWorldSystemsRegistered;

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<VideoState>().is_none() {
            app.add_resource(VideoState::new());
        }

        if app.world.get_resource::<VideoLoaderRegistered>().is_none()
            && app.world.get_resource::<AssetServer>().is_some()
        {
            let server = app
                .world
                .get_resource_mut::<AssetServer>()
                .expect("AssetServer present per the guard above");
            server.register_loader(VideoClipLoader);
            app.add_resource(VideoLoaderRegistered);
        }

        #[cfg(feature = "ui")]
        if app.world.get_resource::<VideoUiScratch>().is_none() {
            app.add_resource(VideoUiScratch::new());
        }

        #[cfg(feature = "ui")]
        if app.world.get_resource::<UiVideoStreams>().is_none() {
            app.add_resource(UiVideoStreams::new());
        }

        #[cfg(feature = "ui")]
        if app.schedule.insert_marker::<VideoSystemsRegistered>() {
            app.add_exclusive_system(acacia_ecs::Phase::LateUpdate, crate::ui::ui_video_system);
            app.add_exclusive_system(
                acacia_ecs::Phase::PreRender,
                crate::ui::video_ui_bind_system,
            );
        }

        #[cfg(feature = "world")]
        {
            app.world
                .register_component::<crate::components::VideoPlayer>("VideoPlayer");
            // Register the node descriptor so a saved world containing a
            // VideoPlayer resolves a descriptor (and the editor's "Add
            // Component" menu offers it). No-op if no NodeComponentRegistry is
            // present (e.g. a runtime app without the node/editor layer).
            if let Some(registry) = app
                .world
                .get_resource_mut::<acacia_node::NodeComponentRegistry>()
            {
                crate::node_descriptors::register_video_descriptors(registry);
            }
            if app
                .world
                .get_resource::<crate::world::WorldVideoTextures>()
                .is_none()
            {
                app.add_resource(crate::world::WorldVideoTextures::new());
            }
            if app
                .world
                .get_resource::<crate::world::WorldVideoStreams>()
                .is_none()
            {
                app.add_resource(crate::world::WorldVideoStreams::new());
            }
            // LateUpdate (before PreRender's collect_draw_lists, which re-uploads
            // the dirty runtime texture to the GPU and rebinds the material).
            if app.schedule.insert_marker::<VideoWorldSystemsRegistered>() {
                app.add_exclusive_system(
                    acacia_ecs::Phase::LateUpdate,
                    crate::world::video_world_system,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_loader::AssetLoaderPlugin;

    #[test]
    fn plugin_installs_state_and_loader() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(VideoPlugin);

        assert!(app.world.get_resource::<VideoState>().is_some());
        assert!(app.world.get_resource::<VideoLoaderRegistered>().is_some());
    }

    #[test]
    #[cfg(feature = "ui")]
    fn reinstall_is_idempotent() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(VideoPlugin);
        app.add_plugin(VideoPlugin);

        // Marker stays set after the first install.
        assert!(!app.schedule.insert_marker::<VideoSystemsRegistered>());
    }

    #[test]
    #[cfg(feature = "ui")]
    fn plugin_installs_video_ui_scratch() {
        let mut app = App::new();
        app.add_plugin(VideoPlugin);

        assert!(app.world.get_resource::<VideoUiScratch>().is_some());
    }
}

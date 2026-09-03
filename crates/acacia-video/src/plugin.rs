//! `VideoPlugin`: registers the video clip loader, playback state, and (with
//! the `ui` feature) the systems that drive `<Video>` UI elements.

use acacia_app::{App, Plugin};
use acacia_loader::AssetServer;

use crate::clip::VideoClipLoader;
use crate::instance::VideoState;
#[cfg(feature = "ui")]
use crate::ui::{UiVideoStreams, VideoUiExtension};

/// Marker resource: the `VideoClipLoader` has been registered with the asset
/// server (guards against double-registration across plugin reinstalls).
struct VideoLoaderRegistered;
impl acacia_ecs::Resource for VideoLoaderRegistered {}

/// Schedule marker so UI systems are registered exactly once.
#[cfg(feature = "ui")]
struct VideoSystemsRegistered;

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

        // A compiled document that writes `<video>` records the video package
        // it needs; a canvas refuses to mount one whose package this runtime
        // has not registered. Installing the plugin is what registers it.
        #[cfg(feature = "ui")]
        {
            if app
                .world
                .get_resource::<acacia_ui::UiPackageRegistry>()
                .is_none()
            {
                app.add_resource(acacia_ui::UiPackageRegistry::new());
            }
            app.world
                .get_resource_mut::<acacia_ui::UiPackageRegistry>()
                .expect("the registry was just inserted when absent")
                .register(acacia_ui::UiPackageDescriptor::from_fragment(
                    &crate::authoring::video_authoring_fragment(),
                ));
        }

        // What the elements do is this package's own: acacia-ui hands them to
        // the extension registered under the descriptor's runtime key, and
        // runs it once a frame. There is no video system in `LateUpdate`.
        #[cfg(feature = "ui")]
        {
            if app
                .world
                .get_resource::<acacia_ui::UiMountedExtensions>()
                .is_none()
            {
                app.add_resource(acacia_ui::UiMountedExtensions::new());
            }
            app.world
                .get_resource_mut::<acacia_ui::UiMountedExtensions>()
                .expect("the extensions were just inserted when absent")
                .register(Box::new(VideoUiExtension));
        }

        #[cfg(feature = "ui")]
        if app.world.get_resource::<UiVideoStreams>().is_none() {
            app.add_resource(UiVideoStreams::new());
        }

        // Frames reach paint through its pump registry rather than through a
        // system of our own: paint runs them inside its upload, where the
        // device and the pipeline it uploads with already exist.
        #[cfg(feature = "ui")]
        if app.schedule.insert_marker::<VideoSystemsRegistered>() {
            if app
                .world
                .get_resource::<acacia_ui_paint::UiDynamicFramePumps>()
                .is_none()
            {
                app.add_resource(acacia_ui_paint::UiDynamicFramePumps::new());
            }
            app.world
                .get_resource_mut::<acacia_ui_paint::UiDynamicFramePumps>()
                .expect("the pumps were just inserted when absent")
                .register(crate::ui::video_ui_bind_pump);
        }
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

//! `VideoPlugin`: registers the video clip loader, playback state, and (with
//! the `ui` feature) the systems that drive `<Video>` UI elements.

use acacia_app::{App, Plugin};
use acacia_loader::AssetServer;

use crate::clip::VideoClipLoader;
use crate::filesystem::VideoFilesystemSettings;
use crate::instance::VideoState;
#[cfg(feature = "ui")]
use crate::ui::VideoUIExtension;

/// Marker resource: the `VideoClipLoader` has been registered with the asset
/// server (guards against double-registration across plugin reinstalls).
struct VideoLoaderRegistered;
impl acacia_ecs::Resource for VideoLoaderRegistered {}

/// Marker resource: the playback shutdown hook has been registered.
struct VideoShutdownRegistered;
impl acacia_ecs::Resource for VideoShutdownRegistered {}

/// Schedule marker so UI systems are registered exactly once.
#[cfg(feature = "ui")]
struct VideoSystemsRegistered;

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.add_event::<crate::events::VideoEvent>();

        if app.world.get_resource::<VideoState>().is_none() {
            app.add_resource(VideoState::new());
        }

        if app.world.get_resource::<VideoShutdownRegistered>().is_none() {
            app.add_resource(VideoShutdownRegistered);
            app.add_shutdown_hook("video-playback", shutdown_video_playback);
            app.add_system(acacia_ecs::Phase::LateUpdate, crate::worker::reap);
            app.schedule.add_system_to_set(
                acacia_ecs::Phase::EarlyUpdate,
                "video_events_flush",
                crate::events::flush_video_events_early_system,
            );
            app.schedule.configure_set_order(
                acacia_ecs::Phase::EarlyUpdate,
                "video_events_flush",
                "script_network_pump",
            );
        }

        // After the state, because applying the setting writes its roots into
        // it -- registering a provider applies its own default, and a default
        // that reached no state would leave the two disagreeing on the first
        // read rather than on the first authored file.
        if app.world.get_resource::<VideoFilesystemSettings>().is_none() {
            app.register_settings::<VideoFilesystemSettings>();
        }

        if app.world.get_resource::<VideoLoaderRegistered>().is_none()
            && app.world.get_resource::<AssetServer>().is_some()
        {
            let mut server = app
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
            if app.world.get_resource::<acacia_ui_mount::UIPackageRegistry>().is_none() {
                app.add_resource(acacia_ui_mount::UIPackageRegistry::new());
            }
            app.world
                .get_resource_mut::<acacia_ui_mount::UIPackageRegistry>()
                .expect("the registry was just inserted when absent")
                .register(acacia_ui_mount::UIPackageDescriptor::from_fragment(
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
                .get_resource::<acacia_ui_mount::UIMountedExtensions>()
                .is_none()
            {
                app.add_resource(acacia_ui_mount::UIMountedExtensions::new());
            }
            app.world
                .get_resource_mut::<acacia_ui_mount::UIMountedExtensions>()
                .expect("the extensions were just inserted when absent")
                .register(Box::new(VideoUIExtension));
        }

        // Frames reach paint through its pump registry rather than through a
        // system of our own: paint runs them inside its upload, where the
        // device and the pipeline it uploads with already exist.
        #[cfg(feature = "ui")]
        if app.schedule.insert_marker::<VideoSystemsRegistered>() {
            if app
                .world
                .get_resource::<acacia_ui_paint::UIDynamicFramePumps>()
                .is_none()
            {
                app.add_resource(acacia_ui_paint::UIDynamicFramePumps::new());
            }
            app.world
                .get_resource_mut::<acacia_ui_paint::UIDynamicFramePumps>()
                .expect("the pumps were just inserted when absent")
                .register(crate::ui::video_ui_bind_pump);
        }
    }
}

fn shutdown_video_playback(world: &mut acacia_ecs::World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let Some(mut video) = world.remove_resource::<VideoState>() else {
        return Ok(());
    };

    #[cfg(feature = "audio")]
    {
        let audio = world.get_resource::<acacia_audio::Audio>();
        let audio_state = audio.as_deref().map(acacia_audio::engine::AudioState::of);
        let mut stop_failed = false;
        for session in video.sessions.values_mut() {
            stop_failed |= !crate::audio_route::stop_audio(session, audio_state);
        }
        let runtime_retired = audio_state.is_some_and(acacia_audio::engine::AudioState::request_stop_all);
        drop(audio);
        if stop_failed && !runtime_retired {
            world.insert_resource(video);
            return Err("audio command queue full while stopping video playback".into());
        }
    }

    video.sessions.clear();
    world.insert_resource(video);
    Ok(())
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

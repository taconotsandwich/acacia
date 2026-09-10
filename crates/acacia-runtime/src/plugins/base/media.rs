use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_media_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-audio", not(feature = "server")))]
    if config.has_package("acacia-audio") {
        app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    // `VfxPlugin` needs only the `AssetServer` (for effect resolution, set up
    // by `AssetLoaderPlugin`) and registers the `ParticleSystem3D` component
    // descriptors before the startup world loads. Render wiring lives in a
    // separate `VfxRenderPlugin` that runs after the geometry render plugins.
    #[cfg(feature = "internal-particles")]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxPlugin);
    }
    // `VideoPlugin` registers the `VideoClip` loader, playback state, and UI
    // video systems before the startup scene begins updating.
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoPlugin);
    }
}

pub(crate) fn start_audio_output(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);
    #[cfg(all(feature = "acacia-audio", not(feature = "server")))]
    if config.has_package("acacia-audio") {
        // Output configuration is immutable once the device opens. Register
        // providers first, then open with the loaded project settings.
        app.add_plugin(acacia_audio::AudioPlugin);
    }
}

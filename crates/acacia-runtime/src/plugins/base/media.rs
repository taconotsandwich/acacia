use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_media_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-audio", not(feature = "server")))]
    if config.has_package("acacia-audio") {
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugin(acacia_audio::AudioPlugin);
        #[cfg(target_arch = "wasm32")]
        app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    // `VfxPlugin` needs only the `AssetServer` (for effect resolution, set up
    // by `AssetLoaderPlugin`) and registers the `ParticleEmitter` component
    // descriptors before the startup world loads. Render wiring lives in a
    // separate `VfxRenderPlugin` that runs after the geometry render plugins.
    #[cfg(feature = "internal-particles")]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxPlugin);
    }
    // `VideoPlugin` is data-only (registers the `VideoClip` loader and the
    // `VideoPlayer` node descriptor). It MUST run before the startup scene
    // loads: `canonicalize`/`deserialize_node_components` drops any component
    // with no registered descriptor, so without this a built game would fail to
    // load a scene authored with a `VideoPlayer`. The fullscreen-cutscene render
    // splice lives in the separate `VideoCutsceneRenderPlugin` (tail plugins).
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoPlugin);
    }
}

use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn add_platform_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = config;

    add_platform_plugins_before_render_core(app, config);
    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_render::RenderGraphPlugin);
    }
}

pub(crate) fn add_platform_plugins_before_render_core(app: &mut App, config: &RuntimeConfig) {
    let _ = config;

    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_mesh::MeshPlugin);
        app.add_plugin(acacia_image::ImagePlugin);
    }
    #[cfg(all(feature = "acacia-input", not(feature = "server")))]
    if config.has_package("acacia-input") {
        app.add_plugin(acacia_input::InputPlugin);
    }
    #[cfg(feature = "internal-physics")]
    if config.has_physics() {
        app.add_plugin(acacia_physics::PhysicsPlugin);
    }
    #[cfg(feature = "acacia-terrain")]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainPlugin);
    }
    #[cfg(all(feature = "acacia-animation", not(feature = "acacia-render3d")))]
    if config.has_package("acacia-animation") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render3d"))]
    if config.has_package("acacia-animation") && !config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(feature = "acacia-cloth")]
    if config.has_package("acacia-cloth") {
        app.add_plugin(acacia_cloth::ClothPlugin);
    }
    #[cfg(feature = "acacia-camera")]
    if config.has_package("acacia-camera") {
        app.add_plugin(acacia_tween::TweenPlugin::default());
    }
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

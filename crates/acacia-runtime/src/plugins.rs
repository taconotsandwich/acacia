use acacia_app::App;

use super::RuntimeConfig;

pub(crate) fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig) {
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.is_2d_only() {
        add_platform_plugins_before_render_core(app, config);
        app.add_plugin(acacia_render::RenderCorePlugin);
        #[cfg(all(
            not(target_arch = "wasm32"),
            feature = "acacia-render",
            not(feature = "server")
        ))]
        app.add_plugin(acacia_gpu::GpuPlugin);
        add_2d_render_pipeline(app);
        apply_runtime_config(app, config);
        add_2d_tail_plugins(app, config);
        return;
    }

    add_platform_plugins_before_gpu(app, config);
    #[cfg(all(
        not(target_arch = "wasm32"),
        feature = "acacia-render",
        not(feature = "server")
    ))]
    app.add_plugin(acacia_gpu::GpuPlugin);
    add_platform_plugins_after_gpu(app, config);
    apply_runtime_config(app, config);
}

fn add_platform_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = config;

    add_platform_plugins_before_render_core(app, config);
    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_render::RenderGraphPlugin);
    }
}

fn add_platform_plugins_before_render_core(app: &mut App, config: &RuntimeConfig) {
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

fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    add_platform_render_plugins_after_gpu(app, config);
    add_platform_tail_plugins(app, config);
}

fn add_platform_render_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render3d", not(feature = "server")))]
    if config.has_package("acacia-render3d") {
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
    }
    #[cfg(all(feature = "acacia-terrain", not(feature = "server")))]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainRenderPlugin);
    }
    #[cfg(all(
        feature = "acacia-animation",
        feature = "acacia-render3d",
        not(feature = "server")
    ))]
    if config.has_package("acacia-animation") && config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationPlugin);
    }
    // `VfxRenderPlugin` appends the vfx billboard feature after the geometry
    // passes that produce the `"depth"` slot (the GBuffer from `UnlitPlugin` /
    // `TerrainRenderPlugin`) and before the UI features, so particles
    // depth-test against the world and draw under the HUD.
    #[cfg(all(feature = "internal-particles", not(feature = "server")))]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxRenderPlugin);
    }
}

fn add_platform_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-ui", not(feature = "server")))]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin);
    }
    // After `UiPlugin` so `ui_overlay` already exists: the cutscene splices in
    // just before it, yielding `tonemap -> video_cutscene -> ui_overlay` so a
    // `CameraNearPlane` video draws over the scene but under the HUD. No-op
    // (warns) if no `RenderPipeline` is present.
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());
    }
    #[cfg(all(feature = "internal-window", not(feature = "server")))]
    if config.has_window_output() {
        app.add_plugin(acacia_winit::WinitPlugin);
    }
}

/// Tail plugins for the 2D-only render path: the UI overlays the 2D
/// pipeline's graph-output target, then windowing closes out the plugin set.
/// Shared by the native and web 2D-only boot paths.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
fn add_2d_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-ui")]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin::with_overlay_target(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
    }
    // Same as the 3D tail: splice the cutscene under the UI overlay so a 2D
    // project with a `CameraNearPlane` video also presents it.
    #[cfg(feature = "acacia-video")]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::new(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
    }
    #[cfg(feature = "internal-window")]
    if config.has_window_output() {
        app.add_plugin(acacia_winit::WinitPlugin);
    }
}

/// Install the 2D render pipeline used when a project skips the 3D material
/// plugins. Creates the `RenderPipeline` resource (if absent) and drives it
/// each frame from `Phase::Render`. Shared by the native and web 2D-only boot
/// paths; must run before the `2D` plugin group so the sprite/tilemap render
/// features have a `RenderPipeline` to register into.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
fn add_2d_render_pipeline(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderPipeline::new());
    }
    app.schedule.add_exclusive_system(
        acacia_ecs::Phase::Render,
        acacia_material::render_pipeline_system,
    );
}

fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-render2d")]
    if config.has_package("acacia-render2d") {
        tracing::info!("registering acacia-render2d package plugins");
        if let Some(angle) = config.isometric_angle {
            tracing::info!("installing IsometricProjection({angle} deg) from acacia.toml");
            app.add_resource(acacia_render2d::IsometricProjection::from_angle_degrees(
                angle,
            ));
        }
        if let Some(scale) = config.y_sort_scale {
            tracing::info!("installing YSortScale({scale}) from acacia.toml");
            app.add_resource(acacia_render2d::YSortScale(scale));
        }
        app.add_plugin(acacia_render2d::SpritePlugin);
        // Mirror the windowing layer's surface size into the sprite
        // `ScreenSize` resource so `prepare_sprite_view_uniform_system`
        // computes a non-degenerate ortho projection.
        #[cfg(all(feature = "internal-window", not(feature = "server")))]
        app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, sync_screen_size_from_window);
    }
    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        app.add_plugin(acacia_physics2d::Physics2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_light2d::Light2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_render2d::SpriteRenderPlugin);
    }
}

#[cfg(all(
    feature = "acacia-render2d",
    feature = "internal-window",
    not(feature = "server")
))]
fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let Some(window) = world.get_resource::<acacia_window::WindowState>() else {
        return;
    };
    let width = window.width;
    let height = window.height;
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_render2d::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_render2d::ScreenSize { width, height });
    }
}

use acacia_app::App;

use crate::RuntimeConfig;

#[cfg(all(feature = "acacia-ui", feature = "acacia-audio", not(feature = "server")))]
#[path = "tail/audio_cues.rs"]
mod audio_cues;

pub(crate) fn add_platform_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    if config.has_package("acacia-rendering")
        && !config.has_package("acacia-rendering3d")
        && let Some(pipeline) = app.world.get_resource_mut::<acacia_render::AcaciaRenderPipeline>()
        && !pipeline.has_feature("acacia::immediate_overlay")
    {
        pipeline.add_feature(Box::new(acacia_render::AcaciaImmediateOverlayFeature));
    }
    #[cfg(all(feature = "acacia-ui", not(feature = "server")))]
    if config.has_package("acacia-ui") {
        let target = if config.has_package("acacia-rendering3d") {
            "ldr"
        } else {
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT
        };
        app.add_plugin(acacia_ui::UIPlugin::with_overlay_target(target));
        #[cfg(feature = "acacia-audio")]
        if config.has_package("acacia-audio") {
            audio_cues::install(app);
        }
    }
    // GraphView projects immutable baked graph assets through ordinary UI, so
    // its loader and projection system are installed only after UIPlugin has
    // created the document/canvas resources it consumes.
    #[cfg(all(feature = "acacia-graph", not(feature = "server")))]
    if config.has_package("acacia-graph") {
        app.add_plugin(acacia_graph_view_ui::GraphViewUIPlugin);
    }
    #[cfg(all(feature = "internal-window", not(feature = "server")))]
    if config.has_window_output() {
        add_window_output(app, config);
    }
}

/// Tail plugins for the 2D-only render path: the UI overlays the 2D
/// pipeline's graph-output target, then windowing closes out the plugin set.
/// Shared by the native and web 2D-only boot paths.
#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
pub(crate) fn add_2d_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-rendering")]
    if config.has_package("acacia-rendering")
        && let Some(pipeline) = app.world.get_resource_mut::<acacia_render::AcaciaRenderPipeline>()
        && !pipeline.has_feature("acacia::immediate_overlay")
    {
        pipeline.add_feature(Box::new(acacia_render::AcaciaImmediateOverlayFeature));
    }
    #[cfg(feature = "acacia-ui")]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UIPlugin::with_overlay_target(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
        #[cfg(feature = "acacia-audio")]
        if config.has_package("acacia-audio") {
            audio_cues::install(app);
        }
    }
    #[cfg(feature = "acacia-graph")]
    if config.has_package("acacia-graph") {
        app.add_plugin(acacia_graph_view_ui::GraphViewUIPlugin);
    }
    #[cfg(feature = "internal-window")]
    if config.has_window_output() {
        add_window_output(app, config);
    }
}

/// The player's window, or for a player its host runs offscreen, the screen
/// the host presents its frames on, reported to the game as that window.
#[cfg(all(feature = "internal-window", not(feature = "server")))]
fn add_window_output(app: &mut App, config: &RuntimeConfig) {
    match config.output {
        crate::PlayerOutput::Window => app.add_plugin(acacia_winit::WinitPlugin),
        crate::PlayerOutput::Offscreen(screen) => app.add_plugin(crate::OffscreenScreenPlugin(screen)),
    };
}

#[cfg(all(test, feature = "acacia-ui", not(feature = "server")))]
#[path = "../tests/plugins/tail/audio_cue_isolation.rs"]
mod ui_audio_cue_isolation_tests;

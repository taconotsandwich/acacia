use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn add_platform_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-ui", not(feature = "server")))]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin);
    }
    // GraphView projects immutable baked graph assets through ordinary UI, so
    // its loader and projection system are installed only after UiPlugin has
    // created the document/canvas resources it consumes.
    #[cfg(all(feature = "acacia-graph", not(feature = "server")))]
    if config.has_package("acacia-graph") {
        app.add_plugin(acacia_graph_view_ui::GraphViewUiPlugin);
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
pub(crate) fn add_2d_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-ui")]
    if config.has_package("acacia-ui") {
        app.add_plugin(acacia_ui::UiPlugin::with_overlay_target(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ));
    }
    #[cfg(feature = "acacia-graph")]
    if config.has_package("acacia-graph") {
        app.add_plugin(acacia_graph_view_ui::GraphViewUiPlugin);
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

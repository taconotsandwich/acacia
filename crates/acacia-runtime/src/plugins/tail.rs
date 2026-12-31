use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn add_platform_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    if config.has_package("acacia-rendering")
        && !config.has_package("acacia-rendering3d")
        && let Some(mut pipeline) = app.world.get_resource_mut::<acacia_render::AcaciaRenderer>()
    {
        let text_target = if pipeline.has_feature("acacia::composite") {
            "ldr"
        } else {
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT
        };
        pipeline.add_feature(Box::new(acacia_render::AcaciaWorldTextFeature::new(text_target, false)));
    }

    #[cfg(all(feature = "acacia-ui", not(feature = "server")))]
    if config.has_package("acacia-ui") {
        let target = if config.has_package("acacia-rendering3d") {
            "ldr"
        } else {
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT
        };
        app.add_plugin(acacia_ui::UIPlugin::with_overlay_target(target));
    }
    #[cfg(all(feature = "internal-window", not(feature = "server")))]
    if config.has_window_output() {
        add_window_output(app, config);
    }
}

/// Tail plugins for the 2D-only render path, shared by the native and web
/// 2D-only boot paths: the same as the standard path's, the UI overlaying the
/// 2D renderer's graph-output target.
#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
pub(crate) fn add_2d_tail_plugins(app: &mut App, config: &RuntimeConfig) {
    add_platform_tail_plugins(app, config);
}

/// The player's window, or for a player its host runs offscreen, the screen
/// the host presents its frames on, reported to the game as that window. A
/// headless player reports the window it would have opened.
#[cfg(all(feature = "internal-window", not(feature = "server")))]
fn add_window_output(app: &mut App, config: &RuntimeConfig) {
    match config.output {
        crate::PlayerOutput::Window => {
            app.add_plugin(acacia_winit::WinitPlugin);
            acacia_window::engine::install_native_file_dialogs(app);
        }
        crate::PlayerOutput::Offscreen(screen) => {
            app.add_plugin(crate::OffscreenScreenPlugin(screen));
        }
        crate::PlayerOutput::Headless => {
            let screen = crate::offscreen_screen::headless_screen(&app.world);
            app.add_plugin(crate::OffscreenScreenPlugin(screen));
        }
    }
}

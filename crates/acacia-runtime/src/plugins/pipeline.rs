use acacia_app::App;

use crate::{PlayerGraphics, RuntimeConfig};

use super::{base, render};

pub(crate) fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) {
    base::add_platform_plugins_before_gpu(app, config);
    add_platform_plugins_from_gpu(app, config, graphics);
}

/// The player's graphics device and every plugin that follows it.
pub(crate) fn add_platform_plugins_from_gpu(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) {
    if !add_gpu_plugin(app, config, graphics) {
        return;
    }
    base::install_video_backends(app, config);
    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    if config.is_2d_only() {
        render::add_post_plugins(app, config);
        super::packages::apply_runtime_config(app, config);
        super::tail::add_2d_tail_plugins(app, config);
        return;
    }
    render::add_platform_plugins_after_gpu(app, config);
}

fn add_gpu_plugin(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) -> bool {
    if !config.has_rendering() {
        return true;
    }
    let _ = &mut *app;
    let _ = (config, &graphics);

    #[cfg(all(not(target_arch = "wasm32"), feature = "acacia-rendering", not(feature = "server")))]
    {
        if config.output == crate::PlayerOutput::Headless {
            crate::graphics::install_without_device(app, config);
            return true;
        }
        let installed = match graphics {
            PlayerGraphics::Open => crate::graphics::install(app, config)
                .and_then(|()| acacia_gpu::GpuPlugin::try_build(app).map_err(|error| error.to_string())),
            PlayerGraphics::Device { device, shaders } => crate::graphics::install_device(app, device, shaders),
        };
        if let Err(error) = installed {
            crate::StartupError::record(app, format!("graphics startup failed: {error}"));
            return false;
        }
        crate::graphics::log_active_backend(&app.world.resource::<acacia_gpu::GpuDevice>());
        #[cfg(feature = "acacia-compute")]
        if config.has_package("acacia-compute") {
            app.add_plugin(acacia_gpu::GpuComputePlugin);
            crate::compute_bridge::install_render_graph_compute_bridge(&mut app.world);
            crate::compute_bridge::install_compute_texture_resolve_system(app);
            crate::compute_bridge::install_compute_shader_reload(&mut app.world);
        }
    }

    true
}

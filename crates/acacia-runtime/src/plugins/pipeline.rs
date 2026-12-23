use acacia_app::App;

use crate::{PlayerGraphics, RuntimeConfig};

use super::{base, render};

pub(crate) fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) {
    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    if config.is_2d_only() {
        add_2d_only_platform_plugins(app, config, graphics);
        return;
    }

    add_standard_platform_plugins(app, config, graphics);
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
fn add_2d_only_platform_plugins(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) {
    base::add_platform_plugins_before_gpu(app, config);
    if !add_gpu_plugin(app, config, graphics) {
        return;
    }
    base::install_video_backends(app, config);
    render::add_post_plugins(app, config);
    super::packages::apply_runtime_config(app, config);
    super::tail::add_2d_tail_plugins(app, config);
}

fn add_standard_platform_plugins(app: &mut App, config: &RuntimeConfig, graphics: PlayerGraphics) {
    base::add_platform_plugins_before_gpu(app, config);
    if !add_gpu_plugin(app, config, graphics) {
        return;
    }
    base::install_video_backends(app, config);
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
            crate::graphics::install_without_device(app);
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
        }
    }

    true
}

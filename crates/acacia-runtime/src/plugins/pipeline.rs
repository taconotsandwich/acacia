use acacia_app::App;

use crate::RuntimeConfig;

use super::{base, packages, render};

pub(crate) fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig) {
    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    if config.is_2d_only() {
        add_2d_only_platform_plugins(app, config);
        return;
    }

    add_standard_platform_plugins(app, config);
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
fn add_2d_only_platform_plugins(app: &mut App, config: &RuntimeConfig) {
    base::add_platform_plugins_before_gpu(app, config);
    if !add_gpu_plugin(app, config) {
        return;
    }
    render::add_post_plugins(app, config);
    packages::apply_runtime_config(app, config);
    super::tail::add_2d_tail_plugins(app, config);
}

fn add_standard_platform_plugins(app: &mut App, config: &RuntimeConfig) {
    base::add_platform_plugins_before_gpu(app, config);
    if !add_gpu_plugin(app, config) {
        return;
    }
    render::add_platform_plugins_after_gpu(app, config);
    packages::apply_runtime_config(app, config);
}

fn add_gpu_plugin(app: &mut App, config: &RuntimeConfig) -> bool {
    let _ = &mut *app;
    let _ = config;

    #[cfg(all(
        not(target_arch = "wasm32"),
        feature = "acacia-rendering",
        not(feature = "server")
    ))]
    {
        if let Err(error) = crate::graphics::install(app, config) {
            crate::StartupFailure::record(app, format!("graphics startup failed: {error}"));
            return false;
        }
        if let Err(error) = acacia_gpu::GpuPlugin::try_build(app) {
            crate::StartupFailure::record(app, format!("graphics startup failed: {error}"));
            return false;
        }
        crate::graphics::log_active_backend(&app.world.resource::<acacia_gpu::GpuDevice>());
        #[cfg(feature = "acacia-compute")]
        if config.has_package("acacia-compute") {
            app.add_plugin(acacia_gpu::GpuComputePlugin);
        }
    }

    true
}

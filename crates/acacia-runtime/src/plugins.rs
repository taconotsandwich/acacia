use acacia_app::App;

#[path = "plugins/base.rs"]
pub(crate) mod base;
#[path = "plugins/packages.rs"]
pub(crate) mod packages;
#[path = "plugins/render.rs"]
pub(crate) mod render;
#[path = "plugins/tail.rs"]
pub(crate) mod tail;

use crate::RuntimeConfig;

pub(crate) fn add_platform_plugins_for_config(app: &mut App, config: &RuntimeConfig) {
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.is_2d_only() {
        base::add_platform_plugins_before_render_core(app, config);
        app.add_plugin(acacia_render::RenderCorePlugin);
        #[cfg(all(
            not(target_arch = "wasm32"),
            feature = "acacia-render",
            not(feature = "server")
        ))]
        app.add_plugin(acacia_gpu::GpuPlugin);
        render::add_2d_render_pipeline(app);
        packages::apply_runtime_config(app, config);
        tail::add_2d_tail_plugins(app, config);
        return;
    }

    base::add_platform_plugins_before_gpu(app, config);
    #[cfg(all(
        not(target_arch = "wasm32"),
        feature = "acacia-render",
        not(feature = "server")
    ))]
    app.add_plugin(acacia_gpu::GpuPlugin);
    render::add_platform_plugins_after_gpu(app, config);
    packages::apply_runtime_config(app, config);
}

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuPlugin};
use acacia_node::NodePlugin;
#[cfg(test)]
use acacia_render::RenderPipeline;
#[cfg(feature = "editor-package-acacia-rendering")]
use std::sync::Arc;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::render2d;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::tilemap;
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui;
#[cfg(feature = "editor-package-acacia-video")]
use super::video;
use super::{pipeline, render3d};

#[cfg(feature = "editor-package-acacia-rendering")]
pub fn create_editor_gpu() -> Result<GpuDevice, acacia_gpu::GpuError> {
    let config = acacia_gpu::adapter::graphics_config_from_adapter_env()?;
    let device = GpuDevice::new_with_backend_factory(
        None,
        &config,
        "wgpu",
        Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )?;
    acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software)
}

#[cfg(test)]
pub fn build_editor_viewport_app() -> App {
    build_editor_viewport_app_with_gpu(shared_test_gpu())
}

#[cfg(any(test, feature = "test-support"))]
pub fn shared_test_gpu() -> Option<GpuDevice> {
    static GPU: acacia_gpu_test_support::GpuTestHarness =
        acacia_gpu_test_support::GpuTestHarness::new();
    GPU.get_or_probe(create_editor_gpu)
}

pub fn build_editor_viewport_app_with_gpu(gpu: Option<GpuDevice>) -> App {
    let mut app = App::new();
    if let Some(gpu) = gpu {
        GpuPlugin::insert_device(&mut app, gpu);
    }
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    #[cfg(feature = "editor-package-acacia-rendering")]
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_SHADER_LIBRARY_PATH"
        )))
        .expect("editor shader library must be a valid baked artifact"),
    )));
    render3d::add_plugins(&mut app);
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    app.add_plugin(acacia_animation3d::AnimationPlugin3D);
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        not(feature = "editor-package-acacia-rendering3d")
    ))]
    app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    render2d::add_plugins(&mut app);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    super::navigation::add_plugin(&mut app);
    #[cfg(feature = "editor-package-acacia-tilemap")]
    tilemap::add_plugins(&mut app);
    // Video playback for UI documents rendered in the World View.
    #[cfg(feature = "editor-package-acacia-video")]
    video::add_ui_plugin(&mut app);
    pipeline::route_editor_viewport_features_through_composite(&mut app);
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::add_plugins(&mut app);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

#[cfg(test)]
#[path = "../tests/viewport_world/app/mod.rs"]
mod tests;

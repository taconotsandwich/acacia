use acacia_app::{App, MinimalPlugins};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuPlugin};
use acacia_node::NodePlugin;
#[cfg(test)]
use acacia_render::RenderPipeline;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::render2d;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::tilemap;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
use super::tilemap3d;
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui;
#[cfg(feature = "editor-package-acacia-video")]
use super::video;
use super::{pipeline, render3d};

#[cfg(test)]
pub fn build_editor_viewport_app() -> App {
    build_editor_viewport_app_with_gpu(shared_test_gpu())
}

/// The device the app would present with: the target's native backend.
#[cfg(any(test, feature = "test-support"))]
pub fn shared_test_gpu() -> Option<GpuDevice> {
    acacia_gpu_test_support::linked_gpu()
}

/// How long a test's capture may take before it fails as hung. Every test in
/// the process draws on the one shared device, so a capture's readback also
/// waits behind the work other running tests submitted; this bounds a hang,
/// not the cost of a frame.
#[cfg(test)]
pub const TEST_CAPTURE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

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
    app.add_plugin(acacia_shader::ShaderPlugin::new(
        crate::editor_shaders::editor_shader_library(),
    ));
    render3d::add_plugins(&mut app);
    #[cfg(feature = "editor-package-acacia-environment3d")]
    app.add_plugin(acacia_environment::EnvironmentPlugin);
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
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    tilemap3d::add_plugins(&mut app);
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

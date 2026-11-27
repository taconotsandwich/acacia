use acacia_app::{App, MinimalPlugins};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuPlugin};
use acacia_node::NodePlugin;
#[cfg(test)]
use acacia_render::RenderPipeline;

use super::{pipeline, render3d};
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn build_editor_viewport_app() -> App {
    build_editor_viewport_app_with_gpu(shared_test_gpu())
}

/// The device the app would present with: the target's native backend.
#[cfg(any(test, feature = "test-support"))]
pub fn shared_test_gpu() -> Option<GpuDevice> {
    acacia_gpu_test_support::linked_gpu()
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
    app.add_plugin(acacia_shader::ShaderPlugin::new(
        acacia_editor_shaders::editor_shader_library(),
    ));
    acacia_editor_host::world_view::stages::apply_world_view_stages(
        &mut app,
        &acacia_editor_host::world_view::stages::WORLD_VIEW_APP_STAGES,
    );
    app
}

#[cfg(test)]
#[path = "../tests/viewport_world/app/mod.rs"]
mod tests;

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static RENDER3D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 0,
    apply: render3d::add_plugins,
};

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static LINKED_APP: WorldViewStage = WorldViewStage {
    package: "acacia-editor",
    order: 10,
    apply: acacia_editor_host::world_view::plugins::add_linked,
};

#[cfg(feature = "rendering2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static RENDER2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 30,
    apply: super::render2d::add_plugins,
};

#[cfg(feature = "rendering2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static RENDER2D_PREP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 32,
    apply: super::render2d::add_render_prep,
};

#[cfg(feature = "rendering2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static RENDER2D_CONSTRUCTORS: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 34,
    apply: super::render2d::register_constructors,
};

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static PIPELINE_APP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering",
    order: 90,
    apply: pipeline::route_editor_viewport_features_through_composite,
};

fn register_transform(app: &mut App) {
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static TRANSFORM_APP: WorldViewStage = WorldViewStage {
    package: "acacia-core",
    order: 110,
    apply: register_transform,
};

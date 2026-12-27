use acacia_app::{App, MinimalPlugins};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{GpuDevice, GpuPlugin};
use acacia_node::NodePlugin;

use super::pipeline;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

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
    #[cfg(test)]
    crate::initialize_editor_registry();
    let mut app = App::new();
    if let Some(gpu) = gpu {
        GpuPlugin::insert_device(&mut app, gpu);
    }
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    acacia_spline::engine::install_splines(&mut app.world);
    app.add_plugin(acacia_gizmos::GizmosPlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    app.add_plugin(acacia_shader::ShaderPlugin::new(
        crate::project_shaders::base_editor_shader_library(),
    ));
    acacia_editor_host::world_view::stages::apply_world_view_stages(
        &mut app,
        acacia_editor_protocol::editor_registry()
            .entries::<WorldViewAppStage>()
            .iter()
            .map(|stage| &stage.0),
    );
    app.world
        .insert_resource(acacia_render::RenderPipelineOverridePolicy::FallbackToDefault);
    app.world
        .insert_resource(acacia_render::RenderPipelineDiagnostics::default());
    app
}

#[cfg(test)]
#[path = "../tests/viewport_world/app/mod.rs"]
mod tests;

const LINKED_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-editor",
    order: 10,
    apply: acacia_editor_host::world_view::plugins::add_linked,
});

const PIPELINE_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-rendering",
    order: 90,
    apply: pipeline::route_editor_viewport_features_through_composite,
});

fn register_transform(app: &mut App) {
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
}

const TRANSFORM_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-core",
    order: 110,
    apply: register_transform,
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(LINKED_APP);
    registry.add(PIPELINE_APP);
    registry.add(TRANSFORM_APP);
    registry.add(crate::world_view_factory::WORLD_VIEW_FACTORY);
}

#[cfg(test)]
pub(super) fn register_tests(registry: &mut acacia_editor_protocol::EditorRegistry) {
    tests::register(registry);
}

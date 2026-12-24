//! The plugins and render features the acacia-rendering3d package adds to
//! the World View's app, and the World View it makes available.

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_editor_host::world_view::factory::WorldViewFactory;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_material::{SkyboxLoadState, UnlitPlugin, load_skybox_cubemap};
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{AcaciaImmediateOverlayFeature, AcaciaRenderer, AcaciaSelectionOutlineFeature};
use acacia_render3d::RenderPlugin3D;
use acacia_rendering_editor::viewport_world::pipeline::EditorViewportPipeline;

fn add_plugins(app: &mut App) {
    app.add_plugin(RenderPlugin3D);
    // The viewport owner has already selected and installed its optional GPU.
    // A failed probe must remain headless rather than trigger a second,
    // panicking device initialization with unrelated default settings.
    app.add_plugin(UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    // The shared post effects are owned by the neutral acacia-post package and
    // arrive with no plugin, so register them here alongside the 3D ones and
    // build their fullscreen pipelines from the same package.
    acacia_post::register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(
        &mut app.world,
    ));
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_line::LinePlugin);
    // The cubemap sky the scene authors, built into the Skybox the sky pass
    // draws, as the player's PBR plugin builds it.
    app.add_resource(SkyboxLoadState::default());
    app.schedule.add_exclusive_system(Phase::PreRender, load_skybox_cubemap);
}

fn remove_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.remove_required_feature("acacia::tonemap", "tonemap");
    pipeline.remove_required_feature("acacia::composite", "composite");
    pipeline.remove_required_feature("acacia::immediate_overlay", "immediate overlay");
}

fn add_tonemap_feature(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
}

fn add_composite_feature(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    pipeline.add_feature(Box::new(AcaciaSelectionOutlineFeature));
    pipeline.add_feature(Box::new(AcaciaImmediateOverlayFeature));
}

fn with_pipeline(app: &mut App, apply: impl FnOnce(&mut EditorViewportPipeline<'_>)) {
    if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
        apply(&mut EditorViewportPipeline::new(&mut pipeline));
    }
}

const RENDER3D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-rendering3d",
    order: 0,
    apply: add_plugins,
});

const RENDER3D_REMOVE: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 30,
    apply: |app| with_pipeline(app, remove_pipeline_features),
};
const TONEMAP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 40,
    apply: |app| with_pipeline(app, add_tonemap_feature),
};
const COMPOSITE: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 80,
    apply: |app| with_pipeline(app, add_composite_feature),
};

/// The World View draws its world through the 3D renderer, so it exists
/// only where this package is linked.
const WORLD_VIEW: WorldViewFactory = WorldViewFactory {
    package: "acacia-rendering3d",
    ..acacia_rendering_editor::world_view_factory::WORLD_VIEW_FACTORY
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDER3D_APP);
    registry.add(RENDER3D_REMOVE);
    registry.add(TONEMAP);
    registry.add(COMPOSITE);
    registry.add(WORLD_VIEW);
}

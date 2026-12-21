//! The fixtures the authored_merge tests share: a constructor registry
//! populated by the real render packages, and the baseline pipelines an
//! authored config merges into.

use acacia_binary::{Table, Value};
use acacia_ecs::World;
use acacia_render::CameraSourceKind;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, AcaciaRendererConfig, RenderPassEvent, engine::RhiRenderGraph,
};

/// A plugin-registered feature the authored catalog does not know. It must
/// survive an additive merge untouched, standing in for the terrain/tilemap
/// features real plugins add directly. It draws just before the forward
/// opaque pass.
struct PluginFeature {
    id: &'static str,
    name: &'static str,
}

impl AcaciaRenderFeature for PluginFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.name
    }
    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }
    fn order(&self) -> i32 {
        -100
    }
    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for PluginFeature {}

/// A registry populated by every render package that owns catalog features, so
/// an authored pipeline can construct exactly the composed set.
pub(super) fn full_registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    acacia_material::register_authored_feature_constructors(&mut registry);
    acacia_post::register_authored_feature_constructors(&mut registry);
    acacia_ui_paint::register_authored_feature_constructors(&mut registry);
    acacia_render2d::render_plugin::register_authored_feature_constructors(&mut registry);
    registry
}

/// Bake a readable authoring fixture into the compiled `AcaciaRendererConfig` the merge
/// authority consumes -- the exact shape the boot consumer applies.
pub(super) fn config_from_toml(source: &str) -> AcaciaRendererConfig {
    let value: Value = toml::from_str(source).expect("test config must parse");
    let payload = acacia_binary::binary_value::encode(&value).unwrap();
    AcaciaRendererConfig::from_binary(&payload).expect("compiled config decodes")
}

/// Build a realistic plugin-assembled deferred baseline, including a plugin-only
/// feature (`acacia::lit_gpu_cull`) no constructor knows, to prove the merge
/// preserves it untouched. Mirrors the runtime order: shadow, light clusters,
/// gbuffer, deferred_lighting, <plugin-only cull>, opaque, skybox, tonemap,
/// ui_overlay, composite.
fn baseline_deferred_pipeline(registry: &RenderFeatureConstructorRegistry) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    for id in [
        "acacia::shadow",
        "acacia::light_clusters",
        "acacia::gbuffer",
        "acacia::deferred_lighting",
    ] {
        pipeline.add_feature(construct(registry, id));
    }
    pipeline.add_feature(Box::new(PluginFeature {
        id: "acacia::lit_gpu_cull",
        name: "Lit GPU Cull",
    }));
    for id in [
        "acacia::opaque",
        "acacia::sky",
        "acacia::tonemap",
        "acacia::ui_overlay",
        "acacia::composite",
    ] {
        pipeline.add_feature(construct(registry, id));
    }
    pipeline
}

/// Build a combined 2D+3D viewport pipeline the way the editor Game View hosts
/// authored renderers: a 3D chain (opaque -> tonemap into the ldr intermediate),
/// a real `sprites` pass targeting that same ldr intermediate, and a `composite`
/// last. It is a legitimate host for a 2D-only renderer without being a pure 2D
/// player shape.
pub(super) fn baseline_combined_pipeline(registry: &RenderFeatureConstructorRegistry) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    for id in ["acacia::opaque", "acacia::tonemap"] {
        pipeline.add_feature(construct(registry, id));
    }
    pipeline.add_feature(Box::new(acacia_render2d::AcaciaSpritesFeature::with_target("ldr")));
    pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    pipeline
}

pub(super) fn construct(
    registry: &RenderFeatureConstructorRegistry,
    id: &str,
) -> Box<dyn acacia_render::engine::NativeRenderFeature> {
    registry
        .construct(id, &Table::new(), CameraSourceKind::Camera3D)
        .unwrap_or_else(|err| panic!("baseline feature {id} constructs: {err}"))
}

pub(super) fn world_with_baseline() -> World {
    let registry = full_registry();
    let mut world = World::new();
    world.insert_resource(baseline_deferred_pipeline(&registry));
    world.insert_resource(registry);
    world
}

pub(super) fn pipeline_ids(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<AcaciaRenderer>()
        .expect("pipeline present")
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect()
}

pub(super) fn position(ids: &[&'static str], id: &str) -> usize {
    ids.iter()
        .position(|candidate| *candidate == id)
        .unwrap_or_else(|| panic!("{id} missing from {ids:?}"))
}

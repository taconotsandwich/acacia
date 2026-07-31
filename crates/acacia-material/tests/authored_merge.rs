//! Additive startup-merge tests for `apply_authored_pipeline`, driven through a
//! constructor registry populated by the real render packages.
//!
//! These moved here from `acacia-scripting-ffi` when the FFI crate stopped
//! carrying its own copy of the authored-renderer machinery: the merge authority
//! and the per-package constructors are the real subjects, so the tests build a
//! `World` + `RenderPipeline` + registry directly and assert through
//! `RenderPipeline::feature_info` instead of the FFI world-ptr helpers.

use acacia_binary::{Table, Value};
use acacia_ecs::World;
use acacia_render::config::{
    apply_authored_pipeline, RenderFeatureConstructorRegistry, RendererContext,
};
use acacia_render::{
    PipelineConfig, PipelineSlot, RenderFeature, RenderGraph, RenderPipeline,
    FRAME_TARGET_GRAPH_OUTPUT,
};

/// A plugin-registered feature the authored catalog does not know. It must
/// survive an additive merge untouched, standing in for the terrain/tilemap
/// features real plugins add directly.
struct PluginFeature {
    id: &'static str,
    name: &'static str,
}

impl RenderFeature for PluginFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.name
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

/// A registry populated by every render package that owns catalog features, so
/// an authored pipeline can construct exactly the composed set.
fn full_registry() -> RenderFeatureConstructorRegistry {
    let mut registry = RenderFeatureConstructorRegistry::new();
    acacia_material::register_authored_feature_constructors(&mut registry);
    acacia_post::register_authored_feature_constructors(&mut registry);
    acacia_ui_paint::register_authored_feature_constructors(&mut registry);
    acacia_render2d::render_plugin::register_authored_feature_constructors(&mut registry);
    registry
}

/// Bake a readable authoring fixture into the compiled `PipelineConfig` the merge
/// authority consumes -- the exact shape the boot consumer applies.
fn config_from_toml(source: &str) -> PipelineConfig {
    let value: Value = toml::from_str(source).expect("test config must parse");
    let payload = acacia_binary::binary_value::encode(&value);
    PipelineConfig::from_binary(&payload).expect("compiled config decodes")
}

/// Build a realistic plugin-assembled deferred baseline, including a plugin-only
/// feature (`acacia::lit_gpu_cull`) no constructor knows, to prove the merge
/// preserves it untouched. Mirrors the runtime order: shadow, gbuffer,
/// deferred_lighting, <plugin-only cull>, opaque, skybox, tonemap, ui_overlay,
/// composite.
fn baseline_deferred_pipeline(registry: &RenderFeatureConstructorRegistry) -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::shadow_csm",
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
        "acacia::opaque_unlit",
        "acacia::skybox",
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
/// a real `render2d` targeting that same ldr intermediate, and a `composite`
/// last. It is a legitimate host for a 2D-only renderer without being a pure 2D
/// player shape.
fn baseline_combined_pipeline(registry: &RenderFeatureConstructorRegistry) -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    for id in ["acacia::opaque_unlit", "acacia::tonemap"] {
        pipeline.add_feature(construct(registry, id));
    }
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    pipeline
}

fn construct(registry: &RenderFeatureConstructorRegistry, id: &str) -> Box<dyn RenderFeature> {
    registry
        .construct(id, &Table::new(), RendererContext::Standard)
        .unwrap_or_else(|err| panic!("baseline feature {id} constructs: {err}"))
}

fn world_with_baseline() -> World {
    let registry = full_registry();
    let mut world = World::new();
    world.insert_resource(baseline_deferred_pipeline(&registry));
    world.insert_resource(registry);
    world
}

fn pipeline_ids(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect()
}

fn position(ids: &[&'static str], id: &str) -> usize {
    ids.iter()
        .position(|candidate| *candidate == id)
        .unwrap_or_else(|| panic!("{id} missing from {ids:?}"))
}

#[test]
fn additive_no_features_is_noop() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);

    let config = config_from_toml(r#"type = "AcaciaRenderer3DAsset""#);
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    assert_eq!(pipeline_ids(&world), before);
}

#[test]
fn additive_inserts_absent_bloom_before_tonemap() {
    let mut world = world_with_baseline();

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.0, intensity = 0.8, scatter = 0.7, max_iterations = 6 }
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let ids = pipeline_ids(&world);
    let bloom = position(&ids, "acacia::bloom");
    let tonemap = position(&ids, "acacia::tonemap");
    let skybox = position(&ids, "acacia::skybox");
    // Inserted directly before tonemap, after skybox -- its canonical home.
    assert!(skybox < bloom, "bloom must follow skybox");
    assert!(bloom < tonemap, "bloom must precede tonemap");
    assert_eq!(
        bloom + 1,
        tonemap,
        "bloom must sit immediately before tonemap"
    );
}

#[test]
fn additive_preserves_plugin_features_and_order() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let after = pipeline_ids(&world);
    // Every baseline feature is still present, and the plugin-only feature keeps
    // its relative position among the others.
    for id in &before {
        assert!(after.contains(id), "baseline feature {id} dropped");
    }
    let cull = position(&after, "acacia::lit_gpu_cull");
    let deferred = position(&after, "acacia::deferred_lighting");
    let opaque = position(&after, "acacia::opaque_unlit");
    assert!(deferred < cull && cull < opaque);
}

#[test]
fn additive_replaces_present_feature_in_place_with_authored_config() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);
    let shadow_index = position(&before, "acacia::shadow_csm");

    // Re-author the already-present shadow_csm feature with explicit settings and
    // disable it. shadow_csm produces no slot another feature requires, so the
    // authored disable is valid; the merge must replace it in place.
    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::shadow_csm"
enabled = false
settings = { atlas_size = 4096, cascade_count = 3, quality = 2 }
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let info = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .feature_info();
    let after: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    // Same length (no insert), same position for shadow_csm (replaced in place).
    assert_eq!(after.len(), before.len());
    assert_eq!(position(&after, "acacia::shadow_csm"), shadow_index);
    // Authored enabled=false won.
    let shadow = info
        .iter()
        .find(|feature| feature.id == "acacia::shadow_csm")
        .expect("shadow present");
    assert!(!shadow.enabled);
}

#[test]
fn additive_replacement_does_not_cross_plugin_only_feature() {
    let mut world = world_with_baseline();

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::deferred_lighting"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let after = pipeline_ids(&world);
    let deferred = position(&after, "acacia::deferred_lighting");
    let cull = position(&after, "acacia::lit_gpu_cull");
    assert!(
        deferred < cull,
        "replacement must not cross plugin-only features: {after:?}"
    );
}

#[test]
fn additive_unknown_feature_id_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::not_a_real_feature"
enabled = true
"#,
    );
    assert!(apply_authored_pipeline(&mut world, &config).is_err());
    // Baseline untouched (planning failed before any mutation).
    assert_eq!(pipeline_ids(&world), before);
}

#[test]
fn additive_removed_volumetric_feature_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::volumetric"
enabled = true
"#,
    );
    assert!(apply_authored_pipeline(&mut world, &config).is_err());
    assert_eq!(pipeline_ids(&world), before);
}

#[test]
fn additive_inserts_advanced_features_in_canonical_order() {
    let mut world = world_with_baseline();

    // The post-lighting probe is `bloom` rather than the original `ssr`: ssr is
    // engine-internal and no package registers a constructor for it, so a baked
    // config can no longer name it. bloom occupies the same post-lighting,
    // pre-tonemap slot and exercises the identical canonical-order insertion.
    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::ssao"
enabled = true

[[features]]
id = "acacia::bloom"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let ids = pipeline_ids(&world);
    assert!(position(&ids, "acacia::gbuffer") < position(&ids, "acacia::depth_copy"));
    assert!(position(&ids, "acacia::depth_copy") < position(&ids, "acacia::decals"));
    assert!(position(&ids, "acacia::decals") < position(&ids, "acacia::ssao"));
    assert!(position(&ids, "acacia::ssao") < position(&ids, "acacia::deferred_lighting"));
    assert!(position(&ids, "acacia::deferred_lighting") < position(&ids, "acacia::bloom"));
    assert!(position(&ids, "acacia::bloom") < position(&ids, "acacia::tonemap"));
}

#[test]
fn additive_rendering_path_mismatch_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);

    // Baseline is deferred; authoring Forward (0) is a loud mismatch.
    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 0

[[features]]
id = "acacia::bloom"
enabled = true
"#,
    );
    assert!(apply_authored_pipeline(&mut world, &config).is_err());
    assert_eq!(pipeline_ids(&world), before);
}

#[test]
fn additive_matching_deferred_path_is_accepted() {
    let mut world = world_with_baseline();

    let config = config_from_toml(
        r#"type = "AcaciaRenderer3DAsset"
rendering_path = 2
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");
}

#[test]
fn additive_2d_renderer_places_composite_before_swapchain_overlay() {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        FRAME_TARGET_GRAPH_OUTPUT,
    )));
    world.insert_resource(pipeline);
    world.insert_resource(full_registry());

    let config = config_from_toml(
        r#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let info = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let overlay = info
        .iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
        .expect("overlay present");
    assert!(overlay
        .requires
        .contains(&PipelineSlot::Color("swapchain".into())));
}

#[test]
fn additive_2d_renderer_reorders_present_composite_before_swapchain_overlay() {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        FRAME_TARGET_GRAPH_OUTPUT,
    )));
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    world.insert_resource(pipeline);
    world.insert_resource(full_registry());

    let config = config_from_toml(
        r#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let ids = pipeline_ids(&world);
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}

#[test]
fn additive_2d_only_keeps_swapchain_render2d_for_settingsless_authored_entries() {
    // BrowserQuest shape: a 2D-only composition (render2d + ui, no render3d, no
    // light2d) whose authored 2D renderer lists render2d and ui_overlay with
    // empty settings tables. The plugin-built baseline targets the swapchain
    // (Render2DFeature::default), matching the real 2D runtime's overlay flavor
    // (UiOverlayTargetFeature::new(FRAME_TARGET_GRAPH_OUTPUT)). No composite
    // exists in a 2D-only player, so a render2d reconstructed to the ldr
    // intermediate would leave the swapchain-targeted overlay unsatisfiable.
    // The settings-less entries must keep the plugin-built instances, so render2d
    // stays on the swapchain and the merged pipeline validates.
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::default()));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        FRAME_TARGET_GRAPH_OUTPUT,
    )));
    world.insert_resource(pipeline);
    world.insert_resource(full_registry());

    let config = config_from_toml(
        r#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("2D-only settings-less merge succeeds");

    let info = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(ids, vec!["acacia::render2d", "acacia::ui_overlay"]);
    // render2d kept its plugin-built swapchain target; nothing flipped it to ldr.
    let render2d = info
        .iter()
        .find(|feature| feature.id == "acacia::render2d")
        .expect("render2d present");
    assert!(
        render2d
            .produces
            .contains(&PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())),
        "render2d must still produce the swapchain target, got {:?}",
        render2d.produces
    );
}

#[test]
fn additive_2d_config_merges_onto_combined_viewport_pipeline() {
    // Regression for the live editor Game View catch: a combined 2D+3D viewport
    // pipeline (3D chain + a real ldr-targeting render2d + composite last) hosts
    // an authored 2D-only renderer shaped like the real project (render2d and
    // ui_overlay, both with empty settings). The merge must accept the combined
    // host, keep render2d on the ldr intermediate, construct ui_overlay as the
    // mid-chain (ldr) variant rather than the swapchain variant, preserve the 3D
    // features, and leave the pipeline valid.
    let registry = full_registry();
    let mut world = World::new();
    world.insert_resource(baseline_combined_pipeline(&registry));
    world.insert_resource(full_registry());

    let config = config_from_toml(
        r#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#,
    );
    apply_authored_pipeline(&mut world, &config)
        .expect("2D config merges onto a combined viewport pipeline");

    let info = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert!(
        ids.contains(&"acacia::opaque_unlit"),
        "3D opaque pass dropped: {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::tonemap"),
        "3D tonemap pass dropped: {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::ui_overlay"),
        "ui_overlay not merged: {ids:?}"
    );

    // render2d kept its plugin-built ldr target -- nothing flipped it to the
    // swapchain-targeting variant a config-derived 2D context would have built.
    let render2d = info
        .iter()
        .find(|feature| feature.id == "acacia::render2d")
        .expect("render2d present");
    assert!(
        render2d
            .produces
            .contains(&PipelineSlot::Color("ldr".into())),
        "render2d must still target the ldr intermediate, got {:?}",
        render2d.produces
    );

    // ui_overlay is the mid-chain (ldr) variant, not the swapchain variant, so it
    // validates before the final composite instead of demanding an unproduced
    // swapchain slot mid-chain.
    let overlay = info
        .iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
        .expect("overlay present");
    assert!(
        overlay
            .requires
            .contains(&PipelineSlot::Color("ldr".into())),
        "ui_overlay must require the ldr intermediate on a combined pipeline, got {:?}",
        overlay.requires
    );
    assert!(
        !overlay
            .requires
            .contains(&PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())),
        "ui_overlay must not require the swapchain on a combined pipeline, got {:?}",
        overlay.requires
    );

    world
        .get_resource::<RenderPipeline>()
        .expect("pipeline present")
        .validate()
        .expect("merged combined pipeline validates");
}

#[test]
fn additive_2d_config_without_render2d_baseline_is_loud_error() {
    // Boundary: the same authored 2D config against a baseline that does NOT host
    // acacia::render2d is still a loud mismatch. Planning fails before any
    // mutation, and the error names the missing host feature.
    let registry = full_registry();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    for id in ["acacia::opaque_unlit", "acacia::tonemap"] {
        pipeline.add_feature(construct(&registry, id));
    }
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    let before: Vec<&'static str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    world.insert_resource(pipeline);
    world.insert_resource(full_registry());

    let config = config_from_toml(
        r#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#,
    );
    let err = apply_authored_pipeline(&mut world, &config)
        .expect_err("2D config against a render2d-less baseline must be a loud error");
    assert!(
        err.contains("does not host"),
        "error must name the missing render2d host, got: {err}"
    );
    // Baseline untouched (planning failed before mutation).
    assert_eq!(pipeline_ids(&world), before);
}

#[test]
fn additive_without_pipeline_resource_is_error() {
    // The FFI path returned an internal error when no world was set; the merge
    // authority's plain-Rust equivalent is a world that carries a registry but no
    // pipeline to merge into.
    let mut world = World::new();
    world.insert_resource(full_registry());

    let config = config_from_toml(r#"type = "AcaciaRenderer3DAsset""#);
    assert!(apply_authored_pipeline(&mut world, &config).is_err());
}

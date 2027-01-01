//! The shared post chain in a 3D renderer composition: an authored
//! `acacia::anti_aliasing` must land after every UI pass that paints `ldr`, so
//! the `anti_aliased_ldr` snapshot composite binds to still carries the HUD.
//!
//! The geometry passes that would produce `hdr` and `depth` belong to
//! `acacia-material` and are stood in for by a local stub feature, so the graph
//! holds only the chain under test. The post, UI and composite features are the
//! real ones, and the merge that places them is the real authority.

use acacia_app::{SortLayer, SortOrder};
use acacia_binary::Table;
use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};
use acacia_render::config::{RenderFeatureConstructorRegistry, apply_authored_pipeline};
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{
    AcaciaRenderFeatureConfig, AcaciaRenderer, AcaciaRendererConfig, FRAME_TARGET_GRAPH_OUTPUT, RenderPassEvent,
    RenderTargetSettings,
};
use acacia_ui_paint::{
    AcaciaUIOverlayTargetFeature, BatchKind, ClipId, UIBatch, UICanvasDrawEntry, UIDrawList, UIOverlayDrawList,
    UIRectInstance, UIScreenCameraDrawList, UIWorldSpaceDrawList,
};
use acacia_window::WindowId;

/// Stands in for the 3D geometry chain `acacia-material` owns: the single
/// producer of the `hdr` colour the post chain resolves and the `depth` the UI
/// passes test against.
struct SceneGeometryStub;

impl AcaciaRenderFeature for SceneGeometryStub {
    fn id(&self) -> &'static str {
        "acacia::opaque"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn name(&self) -> &str {
        "Scene Geometry (stub)"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let settings = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default();

            graph.add_pass("opaque_unlit", |b| {
                b.write_color("hdr", settings.hdr_format);
                b.write_depth("depth", settings.depth_format);
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for SceneGeometryStub {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }
}

/// The pipeline a 3D player boots with before any authored renderer merges:
/// geometry, the shared `hdr -> ldr` tonemap, the HUD overlay `acacia-ui`
/// inserts at composite's index, and composite last.
fn baseline_3d_world() -> World {
    let mut world = World::new();

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SceneGeometryStub));
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaUIOverlayTargetFeature::new("ldr")));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    world.insert_resource(pipeline);

    let mut registry = RenderFeatureConstructorRegistry::ensure_in(&mut world);
    acacia_post::register_authored_feature_constructors(&mut registry);
    acacia_ui_paint::register_authored_feature_constructors(&mut registry);

    world
}

fn seed_ui_draw_lists(world: &mut World) {
    // UI features emit a pass for each painted canvas. Supply actual batches
    // so this graph fixture exercises all three UI paths before anti-aliasing.
    let mut draw_list = UIDrawList::new();
    let [world_entry, camera_entry, overlay_entry] = std::array::from_fn(|index| {
        let view_index = u32::try_from(index).expect("three canvas indices fit u32");
        let entity = world.spawn();
        draw_list
            .rect_instances
            .push(UIRectInstance::solid([8.0; 2], [16.0; 2], [1.0, 0.5, 0.25, 1.0]));
        draw_list.batches.push(UIBatch {
            kind: BatchKind::Rect,
            instance_start: view_index,
            instance_count: 1,
            clip: ClipId::ROOT,
            image_source: None,
            image_sampler: Default::default(),
            transform: None,
            view_slot: 0,
        });
        UICanvasDrawEntry {
            entity,
            target_window: WindowId::PRIMARY,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: (index == 0).then_some(entity),
            view_index,
            view_count: 1,
            layout_size: [64.0; 2],
            screen_rect: None,
            pixels_per_unit: 64.0,
            world_size: [1.0; 2],
            depth_test: index < 2,
            face_camera: false,
            batch_start: index,
            batch_count: 1,
        }
    });
    world.insert_resource(draw_list);
    world.insert_resource(UIWorldSpaceDrawList {
        entries: vec![world_entry],
    });
    world.insert_resource(UIScreenCameraDrawList {
        entries: vec![camera_entry],
    });
    world.insert_resource(UIOverlayDrawList {
        entries: vec![overlay_entry],
    });
}

/// A 3D renderer asset enabling the two camera-bound UI passes and
/// anti-aliasing, none of which the baseline pre-registers.
fn authored_3d_ui_chain() -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".to_string()),
        rendering_path: None,
        settings: Default::default(),
        features: [
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::anti_aliasing",
        ]
        .into_iter()
        .map(|id| AcaciaRenderFeatureConfig {
            id: id.to_string(),
            enabled: true,
            settings: Table::new(),
            event: None,
            order: None,
        })
        .collect(),
        drawn_pass_tags: Vec::new(),
    }
}

fn merged_pipeline_ids(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<AcaciaRenderer>()
        .expect("3D baseline keeps its render pipeline")
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect()
}

#[test]
fn renderer_3d_chain_merges_anti_aliasing_after_every_ui_pass() {
    let mut world = baseline_3d_world();

    apply_authored_pipeline(&mut world, &authored_3d_ui_chain())
        .expect("the authored 3D UI chain merges into the plugin-assembled baseline");

    assert_eq!(
        merged_pipeline_ids(&world),
        vec![
            "acacia::opaque",
            "acacia::tonemap",
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::ui_overlay",
            "acacia::anti_aliasing",
            "acacia::composite"
        ],
        "anti_aliasing must be the last ldr consumer before composite"
    );
}

#[test]
fn renderer_3d_chain_schedules_the_ui_passes_before_anti_aliasing() {
    let mut world = baseline_3d_world();
    seed_ui_draw_lists(&mut world);

    apply_authored_pipeline(&mut world, &authored_3d_ui_chain())
        .expect("the authored 3D UI chain merges into the plugin-assembled baseline");

    let pipeline = world
        .get_resource::<AcaciaRenderer>()
        .expect("3D baseline keeps its render pipeline");
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, GpuTextureId::PLACEHOLDER);
    pipeline.build_graph(&mut graph, &world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("the anti-aliased 3D UI graph must compile");
    let names = compiled_pass_names(&graph, &compiled);
    let position = |name: &str| {
        names
            .iter()
            .position(|&candidate| candidate == name)
            .unwrap_or_else(|| panic!("{name} must survive compilation: {names:?}"))
    };

    let anti_aliasing = position("anti_aliasing");
    // Every UI pass writes "ldr" and anti_aliasing reads it, binding to the
    // latest prior writer. A UI pass scheduled after anti_aliasing would have
    // its contribution dropped: composite consumes "anti_aliased_ldr".
    for ui_pass in ["ui_world_space", "ui_screen_camera", "ui_overlay"] {
        assert!(
            position(ui_pass) < anti_aliasing,
            "{ui_pass} must paint ldr before anti_aliasing snapshots it: {names:?}"
        );
    }
    assert!(
        anti_aliasing < position("composite"),
        "composite reads anti_aliased_ldr, so it must run last: {names:?}"
    );
    assert!(
        position("tonemap") < position("ui_world_space"),
        "the UI passes paint over the tonemapped ldr: {names:?}"
    );
}

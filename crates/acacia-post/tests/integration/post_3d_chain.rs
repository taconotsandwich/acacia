//! The shared post chain in a 3D renderer composition: an authored
//! `acacia::anti_aliasing` must land after every UI pass that paints `ldr`, so
//! the `anti_aliased_ldr` snapshot composite binds to still carries the HUD.
//!
//! `acacia-post` cannot depend on `acacia-material`, so the geometry passes that
//! would produce `hdr` and `depth` are stood in for by a local stub feature. The
//! post, UI and composite features are the real ones, and the merge that places
//! them is the real authority.

use acacia_binary::Table;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::config::{apply_authored_pipeline, RenderFeatureConstructorRegistry};
use acacia_render::debug::compiled_pass_names;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{
    FeatureConfig, PipelineConfig, RenderPipeline, RenderTargetSettings, FRAME_TARGET_GRAPH_OUTPUT,
};
use acacia_ui_paint::{
    BatchKind, ClipId, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiOverlayFeature,
    UiRectInstance, UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
use acacia_window::WindowId;

/// Stands in for the 3D geometry chain `acacia-material` owns: the single
/// producer of the `hdr` colour the post chain resolves and the `depth` the UI
/// passes test against.
struct SceneGeometryStub;

impl RenderFeature for SceneGeometryStub {
    fn id(&self) -> &'static str {
        "acacia::opaque_unlit"
    }

    fn name(&self) -> &str {
        "Scene Geometry (stub)"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();

        graph.add_pass("opaque_unlit", |b| {
            b.write_color("hdr", settings.hdr_format);
            b.write_depth("depth", settings.depth_format);
        });
    }
}

/// The pipeline a 3D player boots with before any authored renderer merges:
/// geometry, the shared `hdr -> ldr` tonemap, the HUD overlay `acacia-ui`
/// inserts at composite's index, and composite last.
fn baseline_3d_world() -> World {
    let mut world = World::new();

    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(SceneGeometryStub));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(UiOverlayFeature));
    pipeline.add_feature(Box::new(CompositeFeature));
    world.insert_resource(pipeline);

    let registry = RenderFeatureConstructorRegistry::ensure_in(&mut world);
    acacia_post::register_authored_feature_constructors(registry);
    acacia_ui_paint::register_authored_feature_constructors(registry);

    world
}

fn seed_ui_draw_lists(world: &mut World) {
    // UI features emit a pass for each painted canvas. Supply actual batches
    // so this graph fixture exercises all three UI paths before anti-aliasing.
    let mut draw_list = UiDrawList::new();
    let [world_entry, camera_entry, overlay_entry] = std::array::from_fn(|index| {
        let view_index = u32::try_from(index).expect("three canvas indices fit u32");
        let entity = world.spawn();
        draw_list.rect_instances.push(UiRectInstance::solid(
            [8.0; 2],
            [16.0; 2],
            [1.0, 0.5, 0.25, 1.0],
        ));
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Rect,
            instance_start: view_index,
            instance_count: 1,
            clip: ClipId::ROOT,
            image_source: None,
            image_sampler: Default::default(),
            transform: None,
            view_slot: 0,
        });
        UiCanvasDrawEntry {
            entity,
            target_window: WindowId::PRIMARY,
            sort_order: 0,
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
    world.insert_resource(UiWorldSpaceDrawList {
        entries: vec![world_entry],
    });
    world.insert_resource(UiScreenCameraDrawList {
        entries: vec![camera_entry],
    });
    world.insert_resource(UiOverlayDrawList {
        entries: vec![overlay_entry],
    });
}

/// A 3D renderer asset enabling the two camera-bound UI passes and
/// anti-aliasing, none of which the baseline pre-registers.
fn authored_3d_ui_chain() -> PipelineConfig {
    PipelineConfig {
        asset_type: Some("AcaciaRendererAsset3D".to_string()),
        rendering_path: None,
        y_sort_scale: None,
        isometric_angle: None,
        features: [
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::anti_aliasing",
        ]
        .into_iter()
        .map(|id| FeatureConfig {
            id: id.to_string(),
            enabled: true,
            settings: Table::new(),
        })
        .collect(),
    }
}

fn merged_pipeline_ids(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<RenderPipeline>()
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
            "acacia::opaque_unlit",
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
        .get_resource::<RenderPipeline>()
        .expect("3D baseline keeps its render pipeline");
    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, TextureHandle::PLACEHOLDER);
    pipeline.build_graph(&mut graph, &world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph
        .compile()
        .expect("the anti-aliased 3D UI graph must compile");
    let names = compiled_pass_names(&graph, &compiled);
    let position = |name: &str| {
        names
            .iter()
            .position(|&candidate| candidate == name)
            .unwrap_or_else(|| panic!("{name} must survive compilation: {names:?}"))
    };

    let anti_aliasing = position("anti_aliasing");
    // Every UI pass of an output writes "ldr" and anti_aliasing reads it,
    // binding to the latest prior writer. A UI pass scheduled after
    // anti_aliasing would have its contribution dropped: composite consumes
    // "anti_aliased_ldr".
    for ui_pass in ["ui_world_space", "ui_screen_camera"] {
        assert!(
            position(ui_pass) < anti_aliasing,
            "{ui_pass} must paint ldr before anti_aliasing snapshots it: {names:?}"
        );
    }
    assert!(
        !names.contains(&"ui_overlay"),
        "the overlay draws over the frame once every output is drawn: {names:?}"
    );
    assert!(
        anti_aliasing < position("composite"),
        "composite reads anti_aliased_ldr, so it must run last: {names:?}"
    );
    assert!(
        position("tonemap") < position("ui_world_space"),
        "the UI passes paint over the tonemapped ldr: {names:?}"
    );
}

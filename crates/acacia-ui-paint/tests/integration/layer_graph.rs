//! The render graph an overlay canvas with isolated layers builds.
//!
//! The planner is pinned next to itself; what this pins is the other half --
//! that the passes the plan turns into are a graph a device will accept. A
//! layer surface is a fixed size attachment written by one pass and sampled by
//! another, and getting either end of that wrong is caught here rather than in
//! a frame: a surface nothing reads fails to compile, a surface with no extent
//! fails to allocate, and passes that wait on each other fail to order.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::{RenderTargetSettings, ScreenSize};
use acacia_ui_api::{UIBlendMode, UIImageSampler};
use acacia_ui_paint::batch::{BatchKind, UIBatch, UICanvasDrawEntry, UIDrawList, UIOverlayDrawList};
use acacia_ui_paint::clip::ClipId;
use acacia_ui_paint::feature::AcaciaUIOverlayFeature;
use acacia_ui_paint::{UIColorMatrix, UIEffect, UILayerId};

const TARGET: u32 = 128;

fn batch() -> UIBatch {
    UIBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    }
}

fn canvas(batch_count: usize) -> UICanvasDrawEntry {
    UICanvasDrawEntry {
        entity: acacia_core::Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_camera: None,
        world_placement: None,
        view_index: 0,
        view_count: 1,
        layout_size: [TARGET as f32, TARGET as f32],
        screen_rect: None,
        pixels_per_unit: 1.0,
        world_size: [0.0, 0.0],
        depth_test: false,
        face_camera: false,
        batch_start: 0,
        batch_count,
    }
}

/// A frame of six batches whose middle holds an isolated layer with a
/// desaturated, faded layer nested inside it.
fn nested_layer_world() -> World {
    let mut world = World::new();
    let mut list = UIDrawList::new();
    list.batches = (0..6).map(|_| batch()).collect();

    let outer = list.layers.open(UILayerId::ROOT, 1, 0.0);
    let inner = list.layers.open(outer, 2, 4.0);
    list.layers.set_chain(
        inner,
        vec![
            UIEffect::ColorMatrix(UIColorMatrix::saturate(0.0)),
            UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5)),
        ],
    );
    list.layers.grow(inner, [20.0, 30.0, 40.0, 50.0]);
    list.layers.close(inner, 4);
    list.layers.close(outer, 5);

    world.insert_resource(list);
    world.insert_resource(UIOverlayDrawList {
        entries: vec![canvas(6)],
    });
    world.insert_resource(ScreenSize::new(TARGET, TARGET));
    world
}

/// The graph as the overlay finds it: the frame target it draws over has
/// already been produced by whatever ran before it.
fn graph_with_target() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(TARGET, TARGET);
    let format = RenderTargetSettings::default().ldr_format;
    graph.add_pass("scene", move |b| {
        b.write_color("ldr", format);
    });
    graph
}

#[test]
fn every_isolated_layer_of_a_canvas_gets_a_surface_and_a_pass() {
    let world = nested_layer_world();
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);

    assert!(graph.has_resource("ui_layer_ldr_1"), "the outer layer");
    assert!(graph.has_resource("ui_layer_ldr_2"), "the inner layer");
    assert!(
        graph.has_resource("ui_layer_ldr_2_filter_1"),
        "the desaturated result the fade reads"
    );
    assert_eq!(
        graph.pass_count(),
        5,
        "the scene, two isolated layers, their color filter, and the overlay"
    );
}

/// One layer put through `chain`, whose blurs are what cost passes of their own.
fn filtered_layer_world(chain: Vec<UIEffect>) -> World {
    let mut world = World::new();
    let mut list = UIDrawList::new();
    list.batches = (0..4).map(|_| batch()).collect();

    let blurred = list.layers.open(UILayerId::ROOT, 1, 9.0);
    list.layers.set_chain(blurred, chain);
    list.layers.grow(blurred, [10.0, 10.0, 60.0, 40.0]);
    list.layers.close(blurred, 3);

    world.insert_resource(list);
    world.insert_resource(UIOverlayDrawList {
        entries: vec![canvas(4)],
    });
    world.insert_resource(ScreenSize::new(TARGET, TARGET));
    world
}

#[test]
fn a_blurred_layer_is_given_the_two_passes_its_blur_is_separated_into() {
    let world = filtered_layer_world(vec![UIEffect::Blur(3.0)]);
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);

    assert!(graph.has_resource("ui_layer_ldr_1"), "what the layer drew");
    assert!(graph.has_resource("ui_layer_ldr_1_filter_1"), "blurred across");
    assert!(
        graph.has_resource("ui_layer_ldr_1_filter_2"),
        "and then down, which is what the composite reads"
    );
    assert!(!graph.has_resource("ui_layer_ldr_1_filter_3"));
    assert_eq!(
        graph.pass_count(),
        5,
        "the scene, the layer, both halves of the blur, and the overlay"
    );
}

fn drop_shadow() -> UIEffect {
    UIEffect::DropShadow {
        offset: [2.0, 3.0],
        deviation: 2.0,
        color: [0.0, 0.0, 0.0, 0.5],
    }
}

/// A drop shadow is a blur and one pass more, which reads both what the blur
/// wrote and what the layer drew before it.
#[test]
fn a_drop_shadow_blurs_the_layer_and_then_lays_the_shadow_beneath_it() {
    let world = filtered_layer_world(vec![drop_shadow()]);
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);

    assert!(graph.has_resource("ui_layer_ldr_1_filter_2"), "the blur");
    assert!(
        graph.has_resource("ui_layer_ldr_1_filter_3"),
        "the shadow beneath the layer, which is what the composite reads"
    );
    assert!(!graph.has_resource("ui_layer_ldr_1_filter_4"));
    assert_eq!(
        graph.pass_count(),
        6,
        "the scene, the layer, the blur's two halves, the shadow, and the overlay"
    );
}

/// A blend that reads its backdrop is composited against a copy of what lies
/// behind the layer, drawn in a pass of its own; a blend the GPU's blend state
/// computes is only the composite.
#[test]
fn only_a_blend_that_reads_its_backdrop_copies_what_lies_behind_the_layer() {
    let world = filtered_layer_world(vec![UIEffect::Blend(UIBlendMode::Overlay)]);
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);
    assert!(graph.has_resource("ui_layer_ldr_1_backdrop"));
    assert_eq!(
        graph.pass_count(),
        4,
        "the scene, the copy of what lies behind the layer, the layer, and the overlay"
    );

    let world = filtered_layer_world(vec![UIEffect::Blend(UIBlendMode::Multiply)]);
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);
    assert!(!graph.has_resource("ui_layer_ldr_1_backdrop"));
    assert_eq!(graph.pass_count(), 3, "the scene, the layer, and the overlay");
}

/// A colour step that another step reads runs as a pass; the last colour step
/// is applied by the composite and needs none.
#[test]
fn an_unfiltered_layer_has_no_filter_pass_and_a_color_filter_has_one() {
    let world = nested_layer_world();
    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);
    assert!(!graph.has_resource("ui_layer_ldr_1_filter_1"));
    assert!(graph.has_resource("ui_layer_ldr_2_filter_1"));
    assert!(!graph.has_resource("ui_layer_ldr_2_filter_2"));
}

#[test]
fn a_canvas_with_no_isolated_layers_builds_the_pass_it_always_did() {
    let mut world = World::new();
    let mut list = UIDrawList::new();
    list.batches = (0..3).map(|_| batch()).collect();
    world.insert_resource(list);
    world.insert_resource(UIOverlayDrawList {
        entries: vec![canvas(3)],
    });
    world.insert_resource(ScreenSize::new(TARGET, TARGET));

    let mut graph = graph_with_target();
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);
    assert_eq!(graph.pass_count(), 2, "the scene and the overlay over it");
    assert!(!graph.has_resource("ui_layer_ldr_1"));
}

/// The graph a layered canvas builds, run on a real device.
///
/// Nothing is drawn: a pass gives up without `UIPipelines`, and building
/// one needs a shader library this crate has no way to compose in a test. What
/// this proves is everything up to the draw -- that the surfaces the planner
/// asked for allocate at the sizes it asked for, that the reads it declared
/// order the passes without a cycle, and that no surface is written and left
/// unread, which is the one shape the graph refuses to compile.
#[test]
fn the_layered_graph_compiles_and_executes_on_a_device() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    for world in [
        nested_layer_world(),
        filtered_layer_world(vec![UIEffect::Blur(3.0)]),
        filtered_layer_world(vec![UIEffect::Blur(1.0), drop_shadow()]),
        filtered_layer_world(vec![UIEffect::Blur(1.0), UIEffect::Blend(UIBlendMode::Overlay)]),
    ] {
        execute_layered_graph(&gpu, world);
    }
}

fn execute_layered_graph(gpu: &acacia_gpu::GpuDevice, world: World) {
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: TARGET,
                height: TARGET,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("ldr"),
    );

    let mut graph = RhiRenderGraph::new(TARGET, TARGET);
    graph.import_texture("ldr", output);
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);
    graph.set_output("ldr");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok(), "{result:?}");
}

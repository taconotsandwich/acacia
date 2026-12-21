use super::*;
use acacia_ecs::RenderLayers;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::{compiled_pass_names, pass_names, to_dot};
use acacia_rhi::TextureFormat;

fn world_ui_setup(cull_second_canvas: bool) -> (World, UICanvasDrawEntry, UICanvasDrawEntry, [UILayerId; 3]) {
    let mut world = World::new();
    world.register_component::<RenderLayers>("RenderLayers");
    let entity_a = world.spawn();
    let entity_b = world.spawn();
    if cull_second_canvas {
        world.add_component(entity_b, RenderLayers(2));
        world.insert_resource(CurrentRenderCamera {
            entity: None,
            is_main: true,
            target_texture: None,
            kind: None,
            culling_mask: 1,
        });
    }

    let (list, entry_a, entry_b, layers) = two_canvas_layered_draw_list_for(entity_a, entity_b);

    world.insert_resource(list);
    world.insert_resource(UIWorldSpaceDrawList {
        entries: vec![entry_a.clone(), entry_b.clone()],
    });
    (world, entry_a, entry_b, layers)
}

#[test]
fn prepared_world_ui_declares_reads_only_for_each_prepared_canvass_root_layers() {
    let empty_world = World::new();
    let mut empty_graph = RhiRenderGraph::new(64, 64);
    assert!(prepare_world_ui_passes(&mut empty_graph, &empty_world, "ldr", TextureFormat::Rgba8UnormSrgb).is_none());

    let (world, entry_a, _, [outer_a, inner_a, root_b]) = world_ui_setup(true);
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });

    let prepared = prepare_world_ui_passes(&mut graph, &world, "ldr", TextureFormat::Rgba8UnormSrgb)
        .expect("visible world UI should prepare layer passes");
    assert_eq!(prepared.entries.len(), 1);
    assert_eq!(prepared.entries[0].id(), entry_a.id());

    let mut handles = None;
    graph.add_pass("world_2d", |b| {
        b.read("ldr");
        handles = Some(prepared.declare_reads(b));
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });

    let handles = handles.unwrap();
    let outer_res = graph
        .resource_id("ui_layer_world_1")
        .expect("prepared root layer surface must exist");
    assert_eq!(handles.get(outer_a), Some((outer_res, None)));
    assert_eq!(handles.get(inner_a), None);
    assert_eq!(handles.get(root_b), None);
    assert_eq!(
        pass_names(&graph),
        ["scene", "ui_layer_world_2", "ui_layer_world_1", "world_2d"]
    );

    let dot = to_dot(&graph);
    assert!(dot.contains("p2 -> p3 [label=\"ui_layer_world_1\"];"), "{dot}");
    assert!(!dot.contains("-> p3 [label=\"ui_layer_world_2\"];"), "{dot}");
    assert!(!dot.contains("ui_layer_world_3"), "{dot}");

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("present", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("prepared world UI graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        ["scene", "ui_layer_world_2", "ui_layer_world_1", "world_2d", "present"]
    );
}

#[test]
fn world_space_feature_build_reads_only_each_canvass_root_layers() {
    let (world, _, _, _) = world_ui_setup(false);

    let mut interleaved = RhiRenderGraph::new(64, 64);
    interleaved.add_pass("scene", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    interleaved.mark_world_ui_interleaved();
    acacia_render::engine::run_feature_passes(&AcaciaUIWorldSpaceFeature::new("ldr", false), &mut interleaved, &world);
    assert_eq!(pass_names(&interleaved), ["scene"]);

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    acacia_render::engine::run_feature_passes(&AcaciaUIWorldSpaceFeature::new("ldr", false), &mut graph, &world);

    assert_eq!(
        pass_names(&graph),
        [
            "scene",
            "ui_layer_world_2",
            "ui_layer_world_1",
            "ui_layer_world_3",
            "ui_world_space",
            "ui_world_space",
        ]
    );
    let dot = to_dot(&graph);
    assert!(dot.contains("p1 -> p2 [label=\"ui_layer_world_2\"];"), "{dot}");
    assert!(dot.contains("p2 -> p4 [label=\"ui_layer_world_1\"];"), "{dot}");
    assert!(dot.contains("p3 -> p5 [label=\"ui_layer_world_3\"];"), "{dot}");
    assert!(!dot.contains("-> p4 [label=\"ui_layer_world_2\"];"), "{dot}");
    assert!(!dot.contains("-> p4 [label=\"ui_layer_world_3\"];"), "{dot}");
    assert!(!dot.contains("-> p5 [label=\"ui_layer_world_1\"];"), "{dot}");
    assert!(!dot.contains("-> p5 [label=\"ui_layer_world_2\"];"), "{dot}");

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("present", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("world space UI graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        [
            "scene",
            "ui_layer_world_2",
            "ui_layer_world_3",
            "ui_layer_world_1",
            "ui_world_space",
            "ui_world_space",
            "present",
        ]
    );
}

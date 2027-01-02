use super::render::full_render_target_scissor;
use super::scissor::{clamp_scissor_to_render_target, scale_scissor_to_target_rect};
use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-2d")]
use acacia_render::ScreenSize;

mod world;

fn entry(target_window: acacia_core::WindowId) -> UICanvasDrawEntry {
    UICanvasDrawEntry {
        entity: acacia_core::Entity::new(0, 1),
        target_window,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_camera: None,
        world_placement: None,
        view_index: 0,
        layout_size: [320.0, 180.0],
        screen_rect: None,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
        view_count: 1,
    }
}

#[test]
fn entries_match_only_the_current_render_window() {
    let primary = entry(PRIMARY_WINDOW_ID);
    let secondary = entry(acacia_core::engine::window_id_from_raw(7));

    assert!(entry_targets_render_window(&primary, PRIMARY_WINDOW_ID));
    assert!(!entry_targets_render_window(&secondary, PRIMARY_WINDOW_ID));
    assert!(entry_targets_render_window(
        &secondary,
        acacia_core::engine::window_id_from_raw(7)
    ));
}

#[test]
fn missing_current_render_window_defaults_to_primary() {
    let world = World::new();
    assert_eq!(current_render_window(&world), PRIMARY_WINDOW_ID);
}

#[test]
fn scissor_rects_are_clamped_to_the_render_target() {
    assert_eq!(
        clamp_scissor_to_render_target([0.0, 2.0, 392.0, 30.0], [0.0, 0.0], [1.0; 2], Some([0, 0, 390, 844])),
        Some([0, 2, 390, 30])
    );
    assert_eq!(
        clamp_scissor_to_render_target([400.0, 0.0, 10.0, 10.0], [0.0, 0.0], [1.0; 2], Some([0, 0, 320, 180])),
        None
    );
    assert_eq!(
        clamp_scissor_to_render_target([0.0, 200.0, 10.0, 10.0], [0.0, 0.0], [1.0; 2], Some([0, 0, 320, 180])),
        None
    );
    assert_eq!(
        clamp_scissor_to_render_target([4.0, 8.0, 16.0, 32.0], [0.0, 0.0], [1.0; 2], None),
        Some([4, 8, 16, 32])
    );
}

/// A layer's batches still name canvas-space clips, and the surface they land
/// in starts at the layer's own origin, so the scissor is the clip moved back
/// by that much and then cut to the surface.
#[test]
fn a_layers_scissor_is_its_clip_moved_into_the_surface() {
    assert_eq!(
        clamp_scissor_to_render_target([100.0, 60.0, 40.0, 30.0], [90.0, 50.0], [1.0; 2], Some([0, 0, 64, 64])),
        Some([10, 10, 40, 30])
    );
    assert_eq!(
        clamp_scissor_to_render_target([100.0, 60.0, 40.0, 30.0], [90.0, 50.0], [1.0; 2], Some([0, 0, 32, 32])),
        Some([10, 10, 22, 22]),
        "a clip reaching past the surface is cut to it"
    );
    assert_eq!(
        clamp_scissor_to_render_target([10.0, 10.0, 20.0, 20.0], [90.0, 50.0], [1.0; 2], Some([0, 0, 64, 64])),
        None,
        "a clip entirely above and left of the layer cuts everything away"
    );
}

#[test]
fn unclipped_overlay_batches_restore_the_full_render_target_scissor() {
    assert_eq!(
        full_render_target_scissor(Some([0, 0, 1280, 720])),
        Some([0, 0, 1280, 720])
    );
    assert_eq!(full_render_target_scissor(Some([0, 0, 0, 720])), None);
    assert_eq!(full_render_target_scissor(None), None);
}

#[test]
fn scaled_scissor_rects_map_canvas_space_to_target_space() {
    assert_eq!(
        scale_scissor_to_target_rect(
            [480.0, 224.0, 96.0, 48.0],
            [0.0, 0.0, 600.0, 280.0],
            Some([0, 0, 600, 280]),
            [960.0, 448.0],
        ),
        Some([300, 140, 60, 30])
    );
}

#[test]
fn scaled_scissor_rects_map_canvas_space_to_offset_target_rect() {
    assert_eq!(
        scale_scissor_to_target_rect(
            [16.0, 16.0, 32.0, 32.0],
            [32.0, 0.0, 64.0, 64.0],
            Some([0, 0, 128, 64]),
            [64.0, 64.0],
        ),
        Some([48, 16, 32, 32])
    );
}

#[test]
fn screen_rect_space_maps_native_rects_into_intermediate_virtual_and_overscan_targets() {
    use super::scissor::clamp_screen_rect_to_render_target;

    // Graph output draws in native output pixels directly.
    let mut graph = RhiRenderGraph::new(32, 32);
    graph.set_native_output_rect(32, 0, 64, 64);
    let direct = ScreenRectSpace::for_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT, &graph);
    assert_eq!(
        direct.map_rect([32, 0, 64, 64], Some((128, 64))),
        [32.0, 0.0, 64.0, 64.0]
    );

    // Pillarbox intermediate target: [32, 0, 64, 64] on 32x32 ldr maps to [0, 0, 32, 32].
    let ldr = ScreenRectSpace::for_target("ldr", &graph);
    assert_eq!(ldr.map_rect([32, 0, 64, 64], Some((32, 32))), [0.0, 0.0, 32.0, 32.0]);

    // Letterbox with smooth_camera 1-texel overscan (34x34 ldr, fractional source_uv).
    let mut smooth_graph = RhiRenderGraph::new(34, 34);
    smooth_graph.set_native_output_rect(0, 32, 64, 64);
    smooth_graph.set_output_upscale(acacia_render::engine::OutputUpscale {
        filter: acacia_render::engine::OutputUpscaleFilter::Nearest,
        source_uv: [0.5 / 34.0, 1.25 / 34.0, 32.5 / 34.0, 33.25 / 34.0],
    });
    let smooth_space = ScreenRectSpace::for_target("ldr", &smooth_graph);
    let mapped = smooth_space.map_rect([0, 32, 64, 64], Some((34, 34)));
    assert!((mapped[0] - 0.5).abs() < 1e-4, "mapped={mapped:?}");
    assert!((mapped[1] - 1.25).abs() < 1e-4, "mapped={mapped:?}");
    assert!((mapped[2] - 32.0).abs() < 1e-4, "mapped={mapped:?}");
    assert!((mapped[3] - 32.0).abs() < 1e-4, "mapped={mapped:?}");

    // Split-screen right camera (native [400, 0, 400, 600]) clips a left-half canvas out.
    let mut right_graph = RhiRenderGraph::new(400, 600);
    right_graph.set_native_output_rect(400, 0, 400, 600);
    let right_space = ScreenRectSpace::for_target("ldr", &right_graph);
    let left_on_right = right_space.map_rect([0, 0, 400, 600], Some((400, 600)));
    assert_eq!(left_on_right, [-400.0, 0.0, 400.0, 600.0]);
    assert_eq!(
        clamp_screen_rect_to_render_target(left_on_right, Some([0, 0, 400, 600])),
        None
    );
}

/// A distinguishable entry on `target_window`: `id` names it.
fn entry_named(id: u32, target_window: acacia_core::WindowId) -> UICanvasDrawEntry {
    UICanvasDrawEntry {
        entity: acacia_core::Entity::new(id, 1),
        ..entry(target_window)
    }
}

#[test]
fn the_pass_draws_for_the_window_it_says_it_is_drawing() {
    let mut world = World::new();
    world.insert_resource(CurrentRenderWindow(acacia_core::engine::window_id_from_raw(4)));
    assert_eq!(
        current_render_window(&world),
        acacia_core::engine::window_id_from_raw(4)
    );
}

#[test]
fn a_camera_canvas_on_another_window_is_not_drawn_by_this_one() {
    let camera = acacia_core::Entity::new(9, 1);
    let elsewhere = UICanvasDrawEntry {
        target_camera: Some(camera),
        ..entry_named(1, acacia_core::engine::window_id_from_raw(7))
    };
    let current = CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    };

    assert!(
        screen_camera_entry_targets_current_camera(&elsewhere, Some(&current), None, false),
        "the camera is the one being drawn, so only the window keeps this entry out"
    );
    assert!(
        !entry_targets_render_window(&elsewhere, PRIMARY_WINDOW_ID),
        "a matching camera does not carry a canvas onto another window's surface"
    );

    // The editor's authoring preview accepts any entry the main camera draws;
    // it still only draws the ones on the window it is drawing.
    let previewed = UICanvasDrawEntry {
        screen_rect: Some([0, 0, 320, 180]),
        ..elsewhere.clone()
    };
    assert!(screen_camera_entry_targets_current_camera(&previewed, None, None, true));
    assert!(!entry_targets_render_window(&previewed, PRIMARY_WINDOW_ID));
}

#[test]
fn drawing_one_window_keeps_the_order_the_entries_were_given_in() {
    let second = acacia_core::engine::window_id_from_raw(1);
    let entries = [
        entry_named(1, PRIMARY_WINDOW_ID),
        entry_named(2, second),
        entry_named(3, PRIMARY_WINDOW_ID),
        entry_named(4, second),
        entry_named(5, PRIMARY_WINDOW_ID),
    ];

    let drawn = |window| {
        entries
            .iter()
            .filter(|entry| entry_targets_render_window(entry, window))
            .map(|entry| entry.entity.index())
            .collect::<Vec<_>>()
    };
    assert_eq!(drawn(PRIMARY_WINDOW_ID), vec![1, 3, 5]);
    assert_eq!(drawn(second), vec![2, 4]);
}

#[test]
fn a_window_graph_builds_passes_only_for_its_own_canvases() {
    let second = acacia_core::engine::window_id_from_raw(1);
    let mut world = World::new();
    world.insert_resource(UIOverlayDrawList {
        entries: vec![
            entry_named(1, PRIMARY_WINDOW_ID),
            entry_named(2, second),
            entry_named(3, second),
        ],
    });
    world.insert_resource(UIDrawList::new());
    let overlay_passes = |world: &World| {
        let mut graph = RhiRenderGraph::new(64, 64);
        graph.add_pass("tonemap", |builder| {
            builder.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
        });
        build_ui_overlay_pass("ldr", &mut graph, world);
        acacia_render::debug::pass_names(&graph)
            .into_iter()
            .filter(|name| *name == "ui_overlay")
            .count()
    };

    world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
    assert_eq!(overlay_passes(&world), 1);
    world.insert_resource(CurrentRenderWindow(second));
    assert_eq!(overlay_passes(&world), 2);
}

#[test]
fn a_window_graph_builds_screen_camera_passes_only_for_its_own_canvases() {
    let second = acacia_core::engine::window_id_from_raw(1);
    let mut world = World::new();
    let mut list = UIDrawList::new();
    let layer = list.layers.open(UILayerId::ROOT, 0, 0.5);
    list.layers.grow(layer, [0.0, 0.0, 16.0, 16.0]);
    list.layers.close(layer, 0);
    world.insert_resource(list);
    world.insert_resource(UIScreenCameraDrawList {
        entries: vec![
            entry_named(1, PRIMARY_WINDOW_ID),
            entry_named(2, second),
            entry_named(3, second),
        ],
    });
    let screen_camera_passes = |world: &World| {
        let mut graph = RhiRenderGraph::new(64, 64);
        graph.add_pass("scene", |builder| {
            builder.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
        });
        acacia_render::engine::run_feature_passes(
            &AcaciaUIScreenCameraTargetFeature::new("ldr", false),
            &mut graph,
            world,
        );
        let names = acacia_render::debug::pass_names(&graph);
        let main_passes = names.iter().filter(|&&name| name == "ui_screen_camera").count();
        let layer_passes = names.iter().filter(|&&name| name.starts_with("ui_layer_")).count();
        (main_passes, layer_passes)
    };

    world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
    assert_eq!(screen_camera_passes(&world), (1, 1));
    world.insert_resource(CurrentRenderWindow(second));
    assert_eq!(screen_camera_passes(&world), (2, 0));
}

#[cfg(feature = "dimension-2d")]
#[test]
fn world_text_raster_density_tracks_dpi_and_camera_extent_without_changing_world_size() {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, WorldTransform2D::identity());
    let mut entry = entry(PRIMARY_WINDOW_ID);
    entry.world_placement = Some(entity);
    entry.layout_size = [64.0; 2];
    entry.world_size = [2.0; 2];
    entry.pixels_per_unit = 32.0;
    world.insert_resource(CurrentRenderView::new(
        Some(entity),
        RenderViewSpace::World2D,
        Mat4::IDENTITY,
        glam::Quat::IDENTITY,
        None,
    ));
    world.insert_resource(ScreenSize::new(64, 64));
    assert_eq!(crate::world_ui_raster_scale(&world, &entry), Some(1.0));
    world.insert_resource(ScreenSize::new(128, 128));
    assert_eq!(crate::world_ui_raster_scale(&world, &entry), Some(2.0));
    let mut providers = acacia_render::CameraViewportProviders::new();
    providers.register_viewport_provider(|world, viewports| {
        let camera = world.resource::<CurrentRenderView>().entity.unwrap();
        viewports.insert(
            camera,
            acacia_render::CameraViewport {
                x: 0.5,
                y: 0.5,
                width: 0.5,
                height: 0.5,
            },
        );
    });
    world.insert_resource(providers);
    assert_eq!(crate::world_ui_raster_scale(&world, &entry), Some(1.0));
    assert_eq!(entry.world_size, [2.0; 2]);
}

fn plain_batch() -> UIBatch {
    UIBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: crate::ClipId::ROOT,
        image_source: None,
        image_sampler: acacia_ui_api::UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    }
}

fn two_canvas_layered_draw_list() -> (UIDrawList, UICanvasDrawEntry, UICanvasDrawEntry, [UILayerId; 3]) {
    two_canvas_layered_draw_list_for(acacia_core::Entity::new(1, 1), acacia_core::Entity::new(2, 1))
}

fn two_canvas_layered_draw_list_for(
    entity_a: acacia_core::Entity,
    entity_b: acacia_core::Entity,
) -> (UIDrawList, UICanvasDrawEntry, UICanvasDrawEntry, [UILayerId; 3]) {
    let mut entry_a = UICanvasDrawEntry {
        entity: entity_a,
        ..entry(PRIMARY_WINDOW_ID)
    };
    entry_a.batch_start = 0;
    entry_a.batch_count = 3;
    let mut entry_b = UICanvasDrawEntry {
        entity: entity_b,
        ..entry(PRIMARY_WINDOW_ID)
    };
    entry_b.batch_start = 3;
    entry_b.batch_count = 2;

    let mut list = UIDrawList::new();
    list.batches = vec![plain_batch(); 5];
    let outer_a = list.layers.open(UILayerId::ROOT, 0, 0.0);
    list.layers.set_canvas(outer_a, entry_a.id());
    let inner_a = list.layers.open(outer_a, 1, 0.0);
    list.layers.grow(inner_a, [2.0, 2.0, 12.0, 12.0]);
    list.layers.close(inner_a, 2);
    list.layers.grow(outer_a, [0.0, 0.0, 24.0, 24.0]);
    list.layers.close(outer_a, 3);

    let root_b = list.layers.open(UILayerId::ROOT, 3, 0.0);
    list.layers.set_canvas(root_b, entry_b.id());
    list.layers.grow(root_b, [0.0, 0.0, 16.0, 16.0]);
    list.layers.close(root_b, 5);

    (list, entry_a, entry_b, [outer_a, inner_a, root_b])
}

#[test]
fn overlay_pass_reads_only_its_own_canvass_root_layers() {
    let (list, entry_a, entry_b, _) = two_canvas_layered_draw_list();
    let mut world = World::new();
    world.insert_resource(list);
    world.insert_resource(UIOverlayDrawList {
        entries: vec![entry_a, entry_b],
    });

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    acacia_render::engine::run_feature_passes(&AcaciaUIOverlayFeature, &mut graph, &world);

    assert_eq!(
        acacia_render::debug::pass_names(&graph),
        [
            "tonemap",
            "ui_layer_ldr_2",
            "ui_layer_ldr_1",
            "ui_overlay",
            "ui_layer_ldr_3",
            "ui_overlay",
        ]
    );
    let dot = acacia_render::debug::to_dot(&graph);
    assert!(dot.contains("p1 -> p2 [label=\"ui_layer_ldr_2\"];"), "{dot}");
    assert!(dot.contains("p2 -> p3 [label=\"ui_layer_ldr_1\"];"), "{dot}");
    assert!(dot.contains("p4 -> p5 [label=\"ui_layer_ldr_3\"];"), "{dot}");
    assert!(!dot.contains("-> p3 [label=\"ui_layer_ldr_2\"];"), "{dot}");
    assert!(!dot.contains("-> p3 [label=\"ui_layer_ldr_3\"];"), "{dot}");
    assert!(!dot.contains("-> p5 [label=\"ui_layer_ldr_1\"];"), "{dot}");

    graph.import_texture("swapchain", acacia_gpu::GpuTextureId::PLACEHOLDER);
    graph.add_pass("present", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    graph.compile().expect("overlay graph should compile");
}

#[test]
fn screen_camera_pass_reads_only_its_own_canvass_root_layers() {
    let (list, entry_a, entry_b, _) = two_canvas_layered_draw_list();
    let mut world = World::new();
    world.insert_resource(list);
    world.insert_resource(UIScreenCameraDrawList {
        entries: vec![entry_a, entry_b],
    });

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |b| {
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    acacia_render::engine::run_feature_passes(
        &AcaciaUIScreenCameraTargetFeature::new("ldr", false),
        &mut graph,
        &world,
    );

    assert_eq!(
        acacia_render::debug::pass_names(&graph),
        [
            "scene",
            "ui_layer_camera_2",
            "ui_layer_camera_1",
            "ui_screen_camera",
            "ui_layer_camera_3",
            "ui_screen_camera",
        ]
    );
    let dot = acacia_render::debug::to_dot(&graph);
    assert!(dot.contains("p1 -> p2 [label=\"ui_layer_camera_2\"];"), "{dot}");
    assert!(dot.contains("p2 -> p3 [label=\"ui_layer_camera_1\"];"), "{dot}");
    assert!(dot.contains("p4 -> p5 [label=\"ui_layer_camera_3\"];"), "{dot}");
    assert!(!dot.contains("-> p3 [label=\"ui_layer_camera_2\"];"), "{dot}");
    assert!(!dot.contains("-> p3 [label=\"ui_layer_camera_3\"];"), "{dot}");
    assert!(!dot.contains("-> p5 [label=\"ui_layer_camera_1\"];"), "{dot}");

    graph.import_texture("swapchain", acacia_gpu::GpuTextureId::PLACEHOLDER);
    graph.add_pass("present", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    graph.compile().expect("screen camera graph should compile");
}

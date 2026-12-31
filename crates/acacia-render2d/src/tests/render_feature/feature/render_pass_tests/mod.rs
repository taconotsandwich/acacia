use super::super::sprite_batch::{cull_and_sort_table_records, fallback_entry_matches_batch};
use super::*;
use crate::gpu_cull::build_slice_schedule;
use crate::gpu_table::SpriteCullParams;
use crate::render_feature::cull_pass::build_cull_params;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::FilterMode;
use glam::Vec2;

#[test]
fn slice_schedule_splits_sprite_draws_at_contributor_sort_boundaries() {
    let k0 = acacia_render::sort_key::encode(SortLayer::new(0), false, SortOrder::new(0), 0.0, 0, 0);
    let k1 = acacia_render::sort_key::encode(SortLayer::new(1), false, SortOrder::new(0), 0.0, 0, 0);
    let schedule = build_slice_schedule(&[k0, k1]);

    assert_eq!(schedule.slice_count(), 3);
    assert_eq!(schedule.boundary_keys.len(), 2);
    assert_eq!(schedule.non_sprite_groups, vec![0..1, 1..2]);
}

#[test]
fn a_3d_view_depth_tests_its_sprites_at_every_sample_count() {
    use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentRenderView, RenderViewSpace};
    use acacia_rhi::TextureFormat;
    use glam::{Mat4, Quat};

    let mut world = World::new();
    world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    // The sprites draw into the target the meshes draw into, at the sample
    // count of the depth that hides them behind nearer meshes.
    for sample_count in [1, 4] {
        let mut graph = RhiRenderGraph::new(64, 64);
        graph.set_sample_count(sample_count);
        graph.add_pass("opaque", |builder| {
            builder.write_color("hdr", TextureFormat::Rgba16Float);
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });
        acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::with_target("hdr"), &mut graph, &world);

        let reads_depth = acacia_render::debug::to_dot(&graph).contains("[label=\"depth\"]");
        assert!(reads_depth, "{sample_count}x");
    }
}

#[test]
fn build_cull_params_sets_viewport_and_cull_bounds_by_view_kind() {
    use crate::camera_selection::RenderCamera2D;
    use crate::camera2d::{Camera2D, ScreenSize};
    use crate::sort::IsometricProjection;
    use crate::units::PixelsPerUnit;

    let mut world = World::new();
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit(2.0));
    world.insert_resource(IsometricProjection {
        axis: Vec2::new(0.5, 1.5),
    });

    let camera_entity = world.spawn();
    let camera = RenderCamera2D {
        entity: camera_entity,
        camera: Camera2D {
            culling_mask: 0b101,
            ..Default::default()
        },
        transform: acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, -4.0), 0.0, glam::Vec2::ONE),
    };
    let cam_params = build_cull_params(&world, Render2DView::Camera2D(camera), 42, true);
    assert_eq!(cam_params.cull_bounds, 1);
    assert_eq!(cam_params.culling_mask, 0b101);
    assert_eq!(cam_params.sprite_count, 42);
    assert_eq!(cam_params.use_first_instance, 1);
    assert_eq!((cam_params.iso_axis_x, cam_params.iso_axis_y), (0.5, 1.5));
    assert!(cam_params.viewport_max_x > cam_params.viewport_min_x);
    assert!(cam_params.viewport_max_y > cam_params.viewport_min_y);

    let world3d = Render2DView::World3D {
        view_projection: glam::Mat4::IDENTITY,
        culling_mask: 0b11,
    };
    let world_params = build_cull_params(&world, world3d, 7, false);
    assert_eq!(world_params.cull_bounds, 0);
    assert_eq!(world_params.culling_mask, 0b11);
    assert_eq!(world_params.sprite_count, 7);
    assert_eq!(world_params.use_first_instance, 0);
}

#[allow(clippy::too_many_arguments)]
fn make_test_sprite_record(
    entity_index: u32,
    entity_gen: u32,
    x: f32,
    y: f32,
    sort_meta: u32,
    atlas: u32,
    normal: u32,
    layer_mask: u32,
) -> crate::gpu_table::GpuSpriteRecord {
    crate::gpu_table::GpuSpriteRecord {
        r0: [10.0, 0.0, x],
        r1: [0.0, 10.0, y],
        prev_r0: [10.0, 0.0, x - 1.0],
        prev_r1: [0.0, 10.0, y],
        pivot_x: 0.5,
        pivot_y: 0.5,
        sort_pos_x: x,
        sort_pos_y: y,
        region_uv_lo: 0,
        region_uv_hi: 0xFFFF_FFFF,
        pivot_packed: 0x8000_8000,
        prev_pivot_packed: 0x8000_8000,
        color_packed: 0xFFFF_FFFF,
        fill_packed: 0x0000_FFFF,
        flags_atlas: crate::instance::pack_flags_atlas(false, false, atlas),
        sort_meta,
        layer_mask,
        normal_index: normal,
        entity_index,
        entity_gen,
    }
}

#[test]
fn cull_and_sort_table_records_filters_sorts_and_matches_batches() {
    use crate::gpu_table::{SORT_MODE_ISO, SORT_MODE_YSORT, encode_sort_meta};

    let make_record = make_test_sprite_record;

    let records = vec![
        // Culled by layer mask.
        make_record(
            1,
            0,
            0.0,
            0.0,
            encode_sort_meta(SortLayer::new(0), SortOrder::new(0), false, 0, false, true, true),
            0,
            0,
            0b10,
        ),
        // Culled by visibility flag.
        make_record(
            2,
            0,
            0.0,
            0.0,
            encode_sort_meta(SortLayer::new(0), SortOrder::new(0), false, 0, false, false, true),
            0,
            0,
            0b01,
        ),
        // Culled by viewport bounds.
        make_record(
            3,
            0,
            500.0,
            0.0,
            encode_sort_meta(SortLayer::new(0), SortOrder::new(0), false, 0, false, true, true),
            0,
            0,
            0b01,
        ),
        // YSort: y = 10 -> depth -10 (draws before y = 2 -> depth -2).
        make_record(
            4,
            0,
            0.0,
            10.0,
            encode_sort_meta(
                SortLayer::new(0),
                SortOrder::new(0),
                false,
                SORT_MODE_YSORT,
                false,
                true,
                true,
            ),
            1,
            2,
            0b01,
        ),
        make_record(
            5,
            0,
            0.0,
            2.0,
            encode_sort_meta(
                SortLayer::new(0),
                SortOrder::new(0),
                false,
                SORT_MODE_YSORT,
                false,
                true,
                true,
            ),
            1,
            3,
            0b01,
        ),
        // Iso sort on layer 1 with tied entity_gen clamped to 0x7FFF.
        make_record(
            9,
            0x9000,
            4.0,
            2.0,
            encode_sort_meta(
                SortLayer::new(1),
                SortOrder::new(0),
                false,
                SORT_MODE_ISO,
                false,
                true,
                true,
            ),
            0,
            0,
            0b01,
        ),
        make_record(
            6,
            0x8000,
            4.0,
            2.0,
            encode_sort_meta(
                SortLayer::new(1),
                SortOrder::new(0),
                false,
                SORT_MODE_ISO,
                false,
                true,
                true,
            ),
            0,
            0,
            0b01,
        ),
    ];

    let params = SpriteCullParams {
        viewport_min_x: -50.0,
        viewport_min_y: -50.0,
        viewport_max_x: 50.0,
        viewport_max_y: 50.0,
        iso_axis_x: 1.0,
        iso_axis_y: 1.0,
        cull_bounds: 1,
        culling_mask: 0b01,
        sprite_count: records.len() as u32,
        sort_capacity: 64,
        slice_count: 1,
        use_first_instance: 1,
    };

    let sorted = cull_and_sort_table_records(&records, &params);
    assert_eq!(sorted.len(), 4);
    assert_eq!((sorted[0].sort_words[2] & 0x7FFF, sorted[0].sort_words[3]), (0, 4));
    assert_eq!((sorted[1].sort_words[2] & 0x7FFF, sorted[1].sort_words[3]), (0, 5));
    // Both clamped to gen 0x7FFF, broken by entity_index 6 < 9.
    assert_eq!((sorted[2].sort_words[2] & 0x7FFF, sorted[2].sort_words[3]), (0x7FFF, 6));
    assert_eq!((sorted[3].sort_words[2] & 0x7FFF, sorted[3].sort_words[3]), (0x7FFF, 9));
    assert_eq!(sorted[0].previous.affine2_row0[2], -1.0);

    // Batch matching ignores normal_index when unlit and enforces it when lit,
    // while always splitting on effective filter_mode.
    assert!(fallback_entry_matches_batch(
        &sorted[1],
        1,
        2,
        FilterMode::Nearest,
        false
    ));
    assert!(!fallback_entry_matches_batch(
        &sorted[1],
        1,
        2,
        FilterMode::Linear,
        false
    ));
    assert!(!fallback_entry_matches_batch(
        &sorted[1],
        1,
        2,
        FilterMode::Nearest,
        true
    ));
    assert!(fallback_entry_matches_batch(
        &sorted[1],
        1,
        3,
        FilterMode::Nearest,
        true
    ));
}

#[test]
fn render2d_target_format_distinguishes_graph_output_ldr_and_hdr() {
    use acacia_gpu::GpuTextureId;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderTargetSettings};
    use acacia_rhi::TextureFormat;

    let mut world = World::new();
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        64,
        64,
        TextureFormat::Bgra8UnormSrgb,
    ));
    let graph = RhiRenderGraph::new(64, 64);
    let settings = RenderTargetSettings {
        hdr_format: TextureFormat::Rgba16Float,
        ldr_format: TextureFormat::Rgba8Unorm,
        ..Default::default()
    };

    assert_eq!(
        render2d_target_format(&world, &graph, &settings, FRAME_TARGET_GRAPH_OUTPUT),
        TextureFormat::Bgra8UnormSrgb
    );
    assert_eq!(
        render2d_target_format(&world, &graph, &settings, "ldr"),
        TextureFormat::Rgba8Unorm
    );
    assert_eq!(
        render2d_target_format(&world, &graph, &settings, "hdr"),
        TextureFormat::Rgba16Float
    );
}

#[test]
fn non_world3d_sprites_ignore_existing_depth_resource() {
    use acacia_rhi::TextureFormat;

    let world = World::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("opaque", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });

    acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::with_target("hdr"), &mut graph, &world);

    let reads_depth = acacia_render::debug::to_dot(&graph).contains("[label=\"depth\"]");
    assert!(!reads_depth);
}

#[cfg(feature = "lighting-2d")]
#[test]
fn lit_2d_normal_target_never_attaches_depth_and_stays_single_sampled_under_msaa() {
    use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentRenderView, RenderViewSpace};
    use acacia_rhi::TextureFormat;
    use glam::{Mat4, Quat};

    // Camera2D view under MSAA 4x with an existing 3D depth target: the lit
    // sprite pass declares SPRITE_NORMAL_TARGET without reading "depth", so
    // the render graph keeps sprite_normal single-sampled (never averaged).
    let mut world_2d = World::new();
    world_2d.insert_resource(acacia_light2d::LightActive2D);
    let mut graph_2d = RhiRenderGraph::new(64, 64);
    graph_2d.set_sample_count(4);
    graph_2d.add_pass("opaque", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });
    acacia_render::engine::run_feature_passes(
        &AcaciaSpritesFeature::with_target("sprite_color"),
        &mut graph_2d,
        &world_2d,
    );
    assert!(graph_2d.has_resource(SPRITE_NORMAL_TARGET));
    assert!(
        !acacia_render::debug::to_dot(&graph_2d).contains("[label=\"depth\"]"),
        "lit 2D pass must not attach depth, keeping sprite_normal single-sampled under MSAA"
    );

    // World3D view under MSAA 4x with LightActive2D: uses forward 2D lighting
    // directly into MSAA hdr with depth test and never declares sprite_normal.
    let mut world_3d = World::new();
    world_3d.insert_resource(acacia_light2d::LightActive2D);
    world_3d.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world_3d.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    let mut graph_3d = RhiRenderGraph::new(64, 64);
    graph_3d.set_sample_count(4);
    graph_3d.add_pass("opaque", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });
    acacia_render::engine::run_feature_passes(
        &AcaciaSpritesFeature::with_target("hdr"),
        &mut graph_3d,
        &world_3d,
    );
    assert!(
        !graph_3d.has_resource(SPRITE_NORMAL_TARGET),
        "World3D view with LightActive2D must forward-light directly and never create MSAA sprite_normal"
    );
    assert!(acacia_render::debug::to_dot(&graph_3d).contains("[label=\"depth\"]"));
}

#[test]
fn cull_and_sort_table_records_iso_projects_y_by_axis() {
    use crate::gpu_table::{SORT_MODE_ISO, encode_sort_meta};

    let meta = encode_sort_meta(
        SortLayer::new(0),
        SortOrder::new(0),
        false,
        SORT_MODE_ISO,
        false,
        true,
        true,
    );
    let records = vec![
        make_test_sprite_record(1, 0, 0.0, 2.0, meta, 0, 0, 0b01),
        make_test_sprite_record(2, 0, 2.0, 0.0, meta, 0, 0, 0b01),
    ];
    let params = SpriteCullParams {
        viewport_min_x: -50.0,
        viewport_min_y: -50.0,
        viewport_max_x: 50.0,
        viewport_max_y: 50.0,
        iso_axis_x: 1.0,
        iso_axis_y: 2.0,
        cull_bounds: 1,
        culling_mask: 0b01,
        sprite_count: records.len() as u32,
        sort_capacity: 64,
        slice_count: 1,
        use_first_instance: 1,
    };

    let sorted = cull_and_sort_table_records(&records, &params);
    assert_eq!(sorted.len(), 2);
    assert_eq!((sorted[0].sort_words[2] & 0x7FFF, sorted[0].sort_words[3]), (0, 1));
    assert_eq!((sorted[1].sort_words[2] & 0x7FFF, sorted[1].sort_words[3]), (0, 2));
}

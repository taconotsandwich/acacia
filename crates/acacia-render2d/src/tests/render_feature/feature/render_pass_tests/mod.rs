use super::super::sprite_batch::{cull_and_sort_table_records, fallback_entry_matches_batch};
use super::*;

#[test]
fn slice_schedule_splits_sprite_draws_at_contributor_sort_boundaries() {
    let k0 = acacia_render::sort_key::encode(0, false, 0, 0.0, 0, 0);
    let k1 = acacia_render::sort_key::encode(1, false, 0, 0.0, 0, 0);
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
        let mut graph = RenderGraph::new(64, 64);
        graph.set_sample_count(sample_count);
        graph.add_pass("opaque", |builder| {
            builder.write_color("hdr", TextureFormat::Rgba16Float);
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });
        SpritesFeature::with_target("hdr").build(&mut graph, &world);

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
    use acacia_ecs::transform2d::GlobalTransform2D;

    let mut world = World::new();
    world.insert_resource(ScreenSize {
        width: 200,
        height: 100,
    });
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
        transform: GlobalTransform2D {
            position: Vec2::new(10.0, -4.0),
            ..Default::default()
        },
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

#[test]
fn cull_and_sort_table_records_filters_sorts_and_matches_batches() {
    use crate::gpu_table::{GpuSpriteRecord, SORT_MODE_ISO, SORT_MODE_YSORT, encode_sort_meta};
    use crate::instance::pack_flags_atlas;

    let make_record = |entity_index: u32,
                       entity_gen: u32,
                       x: f32,
                       y: f32,
                       sort_meta: u32,
                       atlas: u32,
                       normal: u32,
                       layer_mask: u32| GpuSpriteRecord {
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
        flags_atlas: pack_flags_atlas(false, false, atlas),
        sort_meta,
        layer_mask,
        normal_index: normal,
        entity_index,
        entity_gen,
    };

    let records = vec![
        // Culled by layer mask.
        make_record(
            1,
            0,
            0.0,
            0.0,
            encode_sort_meta(0, 0, false, 0, false, true, true),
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
            encode_sort_meta(0, 0, false, 0, false, false, true),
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
            encode_sort_meta(0, 0, false, 0, false, true, true),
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
            encode_sort_meta(0, 0, false, SORT_MODE_YSORT, false, true, true),
            1,
            2,
            0b01,
        ),
        make_record(
            5,
            0,
            0.0,
            2.0,
            encode_sort_meta(0, 0, false, SORT_MODE_YSORT, false, true, true),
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
            encode_sort_meta(1, 0, false, SORT_MODE_ISO, false, true, true),
            0,
            0,
            0b01,
        ),
        make_record(
            6,
            0x8000,
            4.0,
            2.0,
            encode_sort_meta(1, 0, false, SORT_MODE_ISO, false, true, true),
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
    assert_eq!(sorted[0].entity_tie, (0, 4));
    assert_eq!(sorted[1].entity_tie, (0, 5));
    // Both clamped to gen 0x7FFF, broken by entity_index 6 < 9.
    assert_eq!(sorted[2].entity_tie, (0x7FFF, 6));
    assert_eq!(sorted[3].entity_tie, (0x7FFF, 9));
    assert_eq!(sorted[0].previous.affine2_row0[2], -1.0);

    // Batch matching ignores normal_index when unlit and enforces it when lit.
    assert!(fallback_entry_matches_batch(&sorted[1], 1, 2, false));
    assert!(!fallback_entry_matches_batch(&sorted[1], 1, 2, true));
    assert!(fallback_entry_matches_batch(&sorted[1], 1, 3, true));
}

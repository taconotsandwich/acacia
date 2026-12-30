use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;

use acacia_app::RenderLayerMask;
use acacia_core::{AssetId, Entity, Frustum, MaterialPipelineKind};
use acacia_ecs::{World, WorldTransform3D};
use acacia_gpu::{GpuBindGroupId, GpuBufferId, GpuRenderPipelineId};
use acacia_mesh::MeshVertexAttributes;
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderView};
use acacia_render::keyed_sort::{KeyedSortPass, SORT_PADDING};
use acacia_render::{CameraSourceKind, RenderViewSpace};
use acacia_render3d::{
    Camera3D, CameraLens, GpuMesh, INDIRECT_ARGS_STRIDE, InstanceData, InstanceRange, MaterialId, ProjectionType,
};
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

use crate::draw::{AuthoredDrawCommand, DrawCommand, DrawLists, MaterialPassBindGroups};
use crate::material::{AlphaMode, MaterialPassMask};
use crate::opaque_batches::builder::{build_gpu_culled_batch_plan, instance_slice_alignment};
use crate::opaque_batches::transparent::keys::{
    align_up_u32, choose_dispatch_mode, compact_copy_kind, compact_write_kind, compacted_instances_bytes,
    cpu_cull_and_sort_candidates, distance_key_word, effective_slice_alignment, encode_sort_passes,
    extract_view_cull_params, groups_word_offset, has_finite_positive_radius, indirect_args_bytes,
    layer_order_from_sort_key, layer_order_word, layout_transparent_groups, pack_transparent_sort_key,
    resolve_transparent_view_params, slice_byte_range, sort_key_f32_bits, sphere_outside_frustum,
    view_params_from_frustum, workgroup_count,
};
use crate::opaque_batches::transparent::{
    CANDIDATE_WORDS, CompactCopyKind, CompactWriteKind, GROUP_WORDS, INSTANCE_DATA_BYTES, MAX_INTERLEAVED_SLOTS,
    TransparentDispatchMode, TransparentDrawStep, TransparentGroupKey, TransparentGroupPlan, TransparentMeshArgs,
    ViewCullParams, build_draw_steps, build_transparent_plan_unpooled,
};
use crate::opaque_batches::{AlphaVariant, BatchPipelineSpec, KEEP_GI_SENTINEL};
use crate::sort_key::SortKey;

fn gpu_mesh(index_count: u32, buf_bits: u64) -> GpuMesh {
    let buffer = GpuBufferId::from_bits(buf_bits).unwrap();
    GpuMesh {
        vertex_buffer: buffer,
        index_buffer: buffer,
        vertex_count: 4,
        index_count,
        vertex_format: MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    }
}

fn transparent_cmd(
    entity_index: u32,
    slot: u32,
    bg_bits: u64,
    mesh_bits: u64,
    index_count: u32,
    sort_layer: u8,
    sort_order: u16,
) -> DrawCommand {
    let bg = GpuBindGroupId::from_bits(bg_bits).unwrap();
    DrawCommand {
        entity_index,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(index_count, mesh_bits),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::new(1.0, 2.0, 3.0),
        bounds_radius: 4.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(MaterialPassMask::TRANSPARENT, bg),
        slot,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Blend,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::TRANSPARENT,
        shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
        sort_key: SortKey::encode(sort_layer, sort_order, 0, entity_index),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
    }
}

#[test]
fn sort_key_packing_matches_total_cmp_back_to_front_and_padding_bounds() {
    let sample_floats = [
        f32::NEG_INFINITY,
        -100.0,
        -1.0,
        -f32::MIN_POSITIVE,
        -0.0,
        0.0,
        f32::MIN_POSITIVE,
        0.5,
        1.0,
        25.0,
        1e6,
        f32::INFINITY,
    ];
    for pair in sample_floats.windows(2) {
        assert!(
            sort_key_f32_bits(pair[0]) < sort_key_f32_bits(pair[1]),
            "sort_key_f32_bits must preserve f32::total_cmp for {:?} < {:?}",
            pair[0],
            pair[1]
        );
    }

    // Maximum (sort_layer=255, sort_order=65535) must remain strictly below SORT_PADDING.
    assert_eq!(layer_order_word(0, 0), 0);
    assert_eq!(layer_order_word(u8::MAX, u16::MAX), 0x00FF_FFFF);
    assert!(layer_order_word(u8::MAX, u16::MAX) < SORT_PADDING);
    assert_eq!(
        layer_order_from_sort_key(SortKey::encode(0x12, 0x3456, 99, 7)),
        0x0012_3456
    );

    let cam = Vec3::new(1.0, -2.0, 3.0);
    let far = cam + Vec3::new(0.0, 0.0, 10.0);
    let near = cam + Vec3::new(0.0, 0.0, 4.0);
    assert!(
        distance_key_word(far, cam) < distance_key_word(near, cam),
        "farther draws must sort earlier (smaller key word)"
    );

    // Symmetric off-axis coordinates with identical squared distance (9 + 16 == 25) produce bit-exact keys.
    let tie_a = cam + Vec3::new(3.0, 4.0, 0.0);
    let tie_b = cam + Vec3::new(0.0, -5.0, 0.0);
    assert_eq!(distance_key_word(tie_a, cam), distance_key_word(tie_b, cam));
    assert!(
        pack_transparent_sort_key(1, 5, tie_a, cam, 7) < pack_transparent_sort_key(1, 5, tie_b, cam, 42),
        "equal-distance tie must break deterministically by ascending entity_index"
    );
    assert!(
        pack_transparent_sort_key(0, u16::MAX, near, cam, u32::MAX) < pack_transparent_sort_key(1, 0, far, cam, 0),
        "sort_layer must dominate sort_order, distance, and entity_index"
    );
    assert!(
        pack_transparent_sort_key(2, 1, near, cam, u32::MAX) < pack_transparent_sort_key(2, 2, far, cam, 0),
        "sort_order must dominate distance and entity_index within a sort_layer"
    );
}

#[test]
fn radius_and_frustum_boundary_predicates_mirror_wgsl_guards() {
    assert!(!has_finite_positive_radius(0.0));
    assert!(!has_finite_positive_radius(-0.0));
    assert!(!has_finite_positive_radius(-1.0));
    assert!(!has_finite_positive_radius(f32::NEG_INFINITY));
    assert!(!has_finite_positive_radius(f32::INFINITY));
    assert!(!has_finite_positive_radius(f32::NAN));
    assert!(!has_finite_positive_radius(f32::from_bits(0x7F80_0001)));
    assert!(!has_finite_positive_radius(f32::from_bits(0xFF80_0001)));
    assert!(has_finite_positive_radius(f32::from_bits(1)));
    assert!(has_finite_positive_radius(f32::MIN_POSITIVE));
    assert!(has_finite_positive_radius(1.0));
    assert!(has_finite_positive_radius(f32::MAX));

    // Half-space x >= 0 (`dot((1,0,0), p) + 0 >= -r`).
    let planes = [[1.0, 0.0, 0.0, 0.0]; 6];
    assert!(!sphere_outside_frustum([0.0, 0.0, 0.0], 1.0, &planes));
    assert!(
        !sphere_outside_frustum([-1.0, 0.0, 0.0], 1.0, &planes),
        "tangent sphere at dot + w == -radius must remain inside"
    );
    assert!(sphere_outside_frustum([-1.001, 0.0, 0.0], 1.0, &planes));
}

#[test]
fn cpu_cull_and_sort_oracle_reverses_depth_across_views_and_keeps_uncullable_radii() {
    let mut lists = DrawLists::new();
    // Slot 0: z = -4, entity 30, layer 0
    lists
        .transparent
        .push(transparent_cmd(30, 0, 1 << 32, 1 << 32, 36, 0, 0));
    // Slot 1: x = +2, z = 0, entity 40 (tied distance from +-Z with slot 2)
    lists
        .transparent
        .push(transparent_cmd(40, 1, 1 << 32, 1 << 32, 36, 0, 0));
    // Slot 2: x = -2, z = 0, entity 10 (tied distance from +-Z with slot 1, lower entity_index)
    lists
        .transparent
        .push(transparent_cmd(10, 2, 1 << 32, 1 << 32, 36, 0, 0));
    // Slot 3: z = +4, entity 20, layer 0
    lists
        .transparent
        .push(transparent_cmd(20, 3, 1 << 32, 1 << 32, 36, 0, 0));
    // Slot 4: z = +4, entity 50, sort_layer = 1, infinite radius at y = 500 (uncullable!)
    lists
        .transparent
        .push(transparent_cmd(50, 4, 1 << 32, 1 << 32, 36, 1, 0));
    // Slot 5: masked out on render layer bit 2
    lists
        .transparent
        .push(transparent_cmd(60, 5, 1 << 32, 1 << 32, 36, 0, 0));
    // Slot 6: outside frustum at y = 50 with finite positive radius
    lists
        .transparent
        .push(transparent_cmd(70, 6, 1 << 32, 1 << 32, 36, 0, 0));

    let plan = build_transparent_plan_unpooled(&lists, None, true, 256).unwrap();

    let make_inst = |pos: Vec3, bounds_pos: Vec3, entity_index: u32, layer_mask: u32, radius: f32| InstanceData {
        model_matrix: Mat4::from_translation(pos).to_cols_array_2d(),
        bounds_center: bounds_pos.to_array(),
        bounds_radius: radius,
        entity_index,
        layer_mask,
        ..InstanceData::zeroed()
    };
    let instances = vec![
        make_inst(Vec3::new(0.0, 0.0, -4.0), Vec3::new(0.0, 0.0, -4.0), 30, 1, 1.0),
        make_inst(Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), 40, 1, 1.0),
        make_inst(Vec3::new(-2.0, 0.0, 0.0), Vec3::new(-2.0, 0.0, 0.0), 10, 1, 1.0),
        make_inst(Vec3::new(0.0, 0.0, 4.0), Vec3::new(0.0, 0.0, 4.0), 20, 1, 1.0),
        make_inst(
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::new(0.0, 500.0, 0.0),
            50,
            1,
            f32::INFINITY,
        ),
        make_inst(Vec3::ZERO, Vec3::ZERO, 60, 4, 1.0),
        make_inst(Vec3::new(0.0, 50.0, 0.0), Vec3::new(0.0, 50.0, 0.0), 70, 1, 1.0),
    ];

    let cam = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic {
            left: -6.0,
            right: 6.0,
            bottom: -6.0,
            top: 6.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 40.0,
            ..CameraLens::default()
        })
        .with_culling_mask(RenderLayerMask::new(1));

    let tf_pos_z = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 10.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    let view_pos_z = view_params_from_frustum(&cam.frustum(&tf_pos_z), tf_pos_z.position(), 1);
    assert!(sphere_outside_frustum(
        [0.0, 50.0, 0.0],
        1.0,
        &view_pos_z.frustum_planes
    ));
    let order_pos_z: Vec<u32> = cpu_cull_and_sort_candidates(&plan.candidates, &instances, &view_pos_z)
        .into_iter()
        .map(|idx| plan.candidates[idx].entity_index)
        .collect();
    assert_eq!(order_pos_z, vec![30, 10, 40, 20, 50]);

    let tf_neg_z = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, -10.0), Quat::IDENTITY, Vec3::ONE);
    let view_neg_z = view_params_from_frustum(&cam.frustum(&tf_neg_z), tf_neg_z.position(), 1);
    let order_neg_z: Vec<u32> = cpu_cull_and_sort_candidates(&plan.candidates, &instances, &view_neg_z)
        .into_iter()
        .map(|idx| plan.candidates[idx].entity_index)
        .collect();
    assert_eq!(order_neg_z, vec![20, 10, 40, 30, 50]);

    let tf_pos_x = acacia_ecs::engine::world_transform_3d(
        Vec3::new(10.0, 0.0, 0.0),
        Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
        Vec3::ONE,
    );
    let view_pos_x = view_params_from_frustum(&cam.frustum(&tf_pos_x), tf_pos_x.position(), 1);
    let order_pos_x: Vec<u32> = cpu_cull_and_sort_candidates(&plan.candidates, &instances, &view_pos_x)
        .into_iter()
        .map(|idx| plan.candidates[idx].entity_index)
        .collect();
    assert_eq!(order_pos_x, vec![10, 20, 30, 40, 50]);
}

#[test]
fn alignment_counts_bytes_group_layout_and_mode_selection_cover_every_branch() {
    assert_eq!(INSTANCE_DATA_BYTES, 176);
    assert_eq!(CANDIDATE_WORDS, 8);
    assert_eq!(GROUP_WORDS, 8);
    assert_eq!(instance_slice_alignment(16), 1);
    assert_eq!(instance_slice_alignment(32), 2);
    assert_eq!(instance_slice_alignment(256), 16);
    assert_eq!(effective_slice_alignment(true, 256), 1);
    assert_eq!(effective_slice_alignment(false, 256), 16);

    assert_eq!(align_up_u32(5, 0), 5);
    assert_eq!(align_up_u32(0, 16), 0);
    assert_eq!(align_up_u32(1, 16), 16);
    assert_eq!(align_up_u32(16, 16), 16);
    assert_eq!(align_up_u32(17, 16), 32);

    assert_eq!(workgroup_count(0), 0);
    assert_eq!(workgroup_count(1), 1);
    assert_eq!(workgroup_count(64), 1);
    assert_eq!(workgroup_count(65), 2);
    assert_eq!(groups_word_offset(0), 0);
    assert_eq!(groups_word_offset(5), 40);
    assert_eq!(indirect_args_bytes(0), 0);
    assert_eq!(indirect_args_bytes(3), 3 * INDIRECT_ARGS_STRIDE);
    assert_eq!(compacted_instances_bytes(0), 0);
    assert_eq!(compacted_instances_bytes(4), 4 * INSTANCE_DATA_BYTES as u64);

    assert_eq!(
        choose_dispatch_mode(4, 1, true),
        TransparentDispatchMode::SingleGroupUniform
    );
    assert_eq!(
        choose_dispatch_mode(4, 1, false),
        TransparentDispatchMode::SingleGroupMultiMesh
    );
    assert_eq!(
        choose_dispatch_mode(MAX_INTERLEAVED_SLOTS / 2, 2, true),
        TransparentDispatchMode::Interleaved
    );
    assert_eq!(
        choose_dispatch_mode(MAX_INTERLEAVED_SLOTS / 2 + 1, 2, true),
        TransparentDispatchMode::Grouped
    );
    assert_eq!(
        choose_dispatch_mode(usize::MAX, 2, true),
        TransparentDispatchMode::Grouped
    );

    let dummy_key = TransparentGroupKey {
        pipeline: BatchPipelineSpec::Unlit {
            alpha: AlphaVariant::Blend,
            double_sided: false,
        },
        material_bind_group: GpuBindGroupId::from_bits(1 << 32).unwrap(),
        vertex_buffer: GpuBufferId::from_bits(1 << 32).unwrap(),
        index_buffer: GpuBufferId::from_bits(1 << 32).unwrap(),
    };
    let mut g = vec![TransparentGroupPlan {
        key: dummy_key,
        compact_offset: 9,
        indirect_offset: 9,
        uniform_mesh: true,
        compact_stride: 9,
        candidate_count: 5,
        mesh_args: TransparentMeshArgs {
            index_count: 6,
            first_index: 0,
            base_vertex: 0,
        },
    }];
    assert_eq!(
        layout_transparent_groups(TransparentDispatchMode::SingleGroupUniform, &mut g, 5, false, 16),
        (1, 5, 1)
    );
    assert_eq!(
        (g[0].compact_offset, g[0].indirect_offset, g[0].compact_stride),
        (0, 0, 1)
    );

    assert_eq!(
        slice_byte_range(3, 2),
        (
            3 * INSTANCE_DATA_BYTES as u64,
            NonZeroU64::new(2 * INSTANCE_DATA_BYTES as u64).unwrap()
        )
    );
    assert_eq!(
        slice_byte_range(0, 0).1,
        NonZeroU64::new(INSTANCE_DATA_BYTES as u64).unwrap()
    );

    assert_eq!(
        compact_write_kind(TransparentDispatchMode::SingleGroupUniform),
        CompactWriteKind::Single
    );
    assert_eq!(
        compact_write_kind(TransparentDispatchMode::SingleGroupMultiMesh),
        CompactWriteKind::MultiMesh
    );
    assert_eq!(
        compact_write_kind(TransparentDispatchMode::Interleaved),
        CompactWriteKind::Interleaved
    );
    assert_eq!(
        compact_write_kind(TransparentDispatchMode::Grouped),
        CompactWriteKind::Grouped
    );
    assert_eq!(
        compact_copy_kind(TransparentDispatchMode::Grouped),
        CompactCopyKind::MultiGroup
    );
    assert_eq!(
        compact_copy_kind(TransparentDispatchMode::SingleGroupUniform),
        CompactCopyKind::Single
    );
    assert_eq!(
        compact_copy_kind(TransparentDispatchMode::SingleGroupMultiMesh),
        CompactCopyKind::Single
    );
    assert_eq!(
        compact_copy_kind(TransparentDispatchMode::Interleaved),
        CompactCopyKind::Single
    );
}

#[test]
fn encode_sort_passes_aligns_uniform_offsets() {
    assert_eq!(encode_sort_passes(&[], 256), (Vec::new(), Vec::new()));
    let passes = [
        KeyedSortPass { info: [1, 2, 4, 3] },
        KeyedSortPass { info: [2, 4, 4, 3] },
    ];
    let (bytes_zero_align, offsets_zero_align) = encode_sort_passes(&passes, 0);
    assert_eq!(bytes_zero_align.len(), 32);
    assert_eq!(offsets_zero_align, vec![0, 16]);

    let (bytes, offsets) = encode_sort_passes(&passes, 256);
    assert_eq!(bytes.len(), 512);
    assert_eq!(offsets, vec![0, 256]);
    assert_eq!(&bytes[0..16], bytemuck::bytes_of(&passes[0]));
    assert_eq!(&bytes[256..272], bytemuck::bytes_of(&passes[1]));
}

#[test]
fn extract_and_resolve_view_params_handle_2d_rejection_and_opaque_batches_override() {
    let mut empty = World::new();
    let fallback = resolve_transparent_view_params(&empty);
    assert_eq!(fallback.culling_mask, u32::MAX);
    assert_eq!(fallback.camera_position, [0.0, 0.0, 0.0, 1.0]);
    assert!(extract_view_cull_params(&empty).is_none());

    let view_proj = Camera3D::default().projection_matrix();
    empty.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World2D,
        target_texture: None,
        view_projection: view_proj,
        unjittered_view_projection: view_proj,
        previous_view_projection: view_proj,
        jitter: glam::Vec2::ZERO,
        previous_jitter: glam::Vec2::ZERO,
        camera_rotation: Quat::IDENTITY,
    });
    assert!(extract_view_cull_params(&empty).is_none());

    empty.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        target_texture: None,
        view_projection: view_proj,
        unjittered_view_projection: view_proj,
        previous_view_projection: view_proj,
        jitter: glam::Vec2::ZERO,
        previous_jitter: glam::Vec2::ZERO,
        camera_rotation: Quat::IDENTITY,
    });
    empty.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: 0x0f,
    });
    let view_only = extract_view_cull_params(&empty).expect("World3D CurrentRenderView");
    assert_eq!(view_only.culling_mask, 0x0f);
    assert_eq!(
        view_only,
        view_params_from_frustum(&Frustum::from_view_proj(view_proj), Vec3::ZERO, 0x0f)
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let cam = world.spawn();
    world.add_component(
        cam,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
            .with_lens(CameraLens {
                field_of_view: std::f32::consts::FRAC_PI_3,
                near_clip: 0.1,
                far_clip: 200.0,
                ..CameraLens::default()
            })
            .with_culling_mask(RenderLayerMask::new(0xAA)),
    );
    world.add_component(
        cam,
        acacia_ecs::engine::world_transform_3d(Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY, Vec3::ONE),
    );
    let cam_params = extract_view_cull_params(&world).expect("Camera3D params");
    assert_eq!(cam_params.culling_mask, 0xAA);
    assert_eq!(cam_params.camera_position, [1.0, 2.0, 3.0, 1.0]);

    // A 2D output in a world that also holds a 3D camera must still return None from extract_view_cull_params.
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World2D,
        target_texture: None,
        view_projection: Mat4::IDENTITY,
        unjittered_view_projection: Mat4::IDENTITY,
        previous_view_projection: Mat4::IDENTITY,
        jitter: glam::Vec2::ZERO,
        previous_jitter: glam::Vec2::ZERO,
        camera_rotation: Quat::IDENTITY,
    });
    assert!(extract_view_cull_params(&world).is_none());
    world.remove_resource::<CurrentRenderView>();

    // When OpaqueBatches carries CompactCullMode::FrustumAndLayer + view_camera_position, it wins over main camera.
    let extra_planes = [[1.0, 0.0, 0.0, -5.0]; 6];
    let gpu_culled = build_gpu_culled_batch_plan(Vec::new(), extra_planes, 0x55, true, 256)
        .with_view_transparent(None, Some(Vec3::new(-4.0, 5.0, -6.0)));
    world.insert_resource(gpu_culled);
    let resolved = resolve_transparent_view_params(&world);
    assert_eq!(resolved.frustum_planes, extra_planes);
    assert_eq!(resolved.culling_mask, 0x55);
    assert_eq!(resolved.camera_position, [-4.0, 5.0, -6.0, 1.0]);

    // Without view_camera_position on OpaqueBatches, resolve falls back to active camera position.
    let gpu_culled_no_pos =
        build_gpu_culled_batch_plan(Vec::new(), extra_planes, 0x33, true, 256).with_view_transparent(None, None);
    world.insert_resource(gpu_culled_no_pos);
    let resolved_fallback = resolve_transparent_view_params(&world);
    assert_eq!(resolved_fallback.culling_mask, 0x33);
    assert_eq!(resolved_fallback.camera_position, [1.0, 2.0, 3.0, 1.0]);
}

#[test]
fn build_plan_filters_skips_packs_gi_overrides_and_routes_pipeline_specs() {
    let mut lists = DrawLists::new();
    assert!(build_transparent_plan_unpooled(&lists, None, true, 256).is_none());

    // Authored draw with empty pipelines or zero indices, and builtin draws missing TRANSPARENT,
    // bind group, index_count, or instances are skipped.
    lists.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(1, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(3, 1 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: 0,
        pipelines: Arc::from([]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        instances: None,
    });
    lists.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(1, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(0, 1 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: 0,
        pipelines: Arc::from([GpuRenderPipelineId::from_bits(1 << 32).unwrap()]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        instances: None,
    });
    lists.transparent.push(DrawCommand {
        material_passes: MaterialPassMask::FORWARD,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        ..transparent_cmd(2, 1, 1 << 32, 1 << 32, 6, 0, 0)
    });
    lists.transparent.push(DrawCommand {
        material_bind_groups: MaterialPassBindGroups::default(),
        ..transparent_cmd(3, 2, 1 << 32, 1 << 32, 6, 0, 0)
    });
    lists.transparent.push(transparent_cmd(3, 2, 1 << 32, 1 << 32, 0, 0, 0));
    lists.transparent.push(DrawCommand {
        instances: Some(InstanceRange { first: 5, count: 0 }),
        ..transparent_cmd(4, 3, 1 << 32, 1 << 32, 6, 0, 0)
    });
    assert!(build_transparent_plan_unpooled(&lists, None, true, 256).is_none());

    // Add PBR entity draw with lightmap UVs + crossfade, and PBR static batch range (crossfade suppressed).
    let mut uv1_cmd = DrawCommand {
        pipeline_kind: MaterialPipelineKind::Pbr,
        crossfade: true,
        double_sided: true,
        ..transparent_cmd(10, 4, 1 << 32, 1 << 32, 12, 2, 5)
    };
    uv1_cmd.gpu_mesh.has_lightmap_uvs = true;
    lists.transparent.push(uv1_cmd);
    lists.transparent.push(DrawCommand {
        pipeline_kind: MaterialPipelineKind::Lit,
        crossfade: true,
        instances: Some(InstanceRange { first: 8, count: 2 }),
        ..transparent_cmd(11, 0, 2 << 32, 1 << 32, 12, 2, 6)
    });
    lists.transparent.push(DrawCommand {
        pipeline_kind: MaterialPipelineKind::Stylized,
        crossfade: true,
        ..transparent_cmd(12, 10, 3 << 32, 1 << 32, 12, 2, 7)
    });

    let gi_map = HashMap::from([(10u32, 77u32)]);
    let spec_plan = build_transparent_plan_unpooled(&lists, Some(&gi_map), true, 256).expect("multi-pipeline plan");
    assert_eq!(
        spec_plan.groups[0].key.pipeline,
        BatchPipelineSpec::Pbr {
            crossfade: true,
            double_sided: true,
        }
    );
    assert_eq!(
        spec_plan.groups[1].key.pipeline,
        BatchPipelineSpec::Lit {
            alpha: AlphaVariant::Blend,
            crossfade: false,
        },
        "static batch range must suppress crossfade variant"
    );
    assert_eq!(
        spec_plan.groups[2].key.pipeline,
        BatchPipelineSpec::Stylized {
            alpha: AlphaVariant::Blend,
            crossfade: true,
        }
    );
    assert_eq!(spec_plan.candidates[0].gi_override, 77);
    assert_eq!(spec_plan.candidates[1].gi_override, KEEP_GI_SENTINEL);
    assert_eq!(spec_plan.candidates[2].gi_override, KEEP_GI_SENTINEL);
    assert_eq!(spec_plan.candidates[3].gi_override, 0);

    // Verify SingleGroupUniform packing and params on one shared group.
    let mut single = DrawLists::new();
    let mut single_uv = transparent_cmd(10, 4, 1 << 32, 1 << 32, 12, 2, 5);
    single_uv.gpu_mesh.has_lightmap_uvs = true;
    single.transparent.push(single_uv);
    single.transparent.push(DrawCommand {
        instances: Some(InstanceRange { first: 8, count: 2 }),
        ..transparent_cmd(11, 0, 1 << 32, 1 << 32, 12, 2, 6)
    });
    let plan = build_transparent_plan_unpooled(&single, Some(&gi_map), false, 256).expect("single group plan");
    assert_eq!(plan.mode, TransparentDispatchMode::SingleGroupUniform);
    assert_eq!(plan.candidates.len(), 3);
    assert_eq!(plan.groups.len(), 1);
    assert_eq!(plan.compacted_instance_slots, 3);
    assert_eq!(plan.indirect_arg_count, 1);
    assert_eq!(plan.cull_workgroups(), 1);
    assert_eq!(plan.candidate_workgroups(), 1);
    assert_eq!(plan.group_workgroups(), 1);
    assert_eq!(plan.sort_entries_bytes(), 4 * 16);
    assert_eq!(plan.indirect_args_bytes(), INDIRECT_ARGS_STRIDE);
    assert_eq!(plan.compacted_instances_bytes(), 3 * INSTANCE_DATA_BYTES as u64);

    let words = plan.packed_input_words();
    assert_eq!(words.len(), 3 * CANDIDATE_WORDS + GROUP_WORDS);
    assert_eq!(words[0], 4);
    assert_eq!(words[3], 10);
    assert_eq!(words[4], 77);
    assert_eq!(words[CANDIDATE_WORDS + 4], KEEP_GI_SENTINEL);
    assert_eq!(words[3 * CANDIDATE_WORDS + 4], 3);

    let view = ViewCullParams {
        frustum_planes: [[0.0; 4]; 6],
        camera_position: [0.0, 0.0, 0.0, 1.0],
        culling_mask: 0x0f,
    };
    let params = plan.build_params(view);
    assert_eq!(params.candidate_count, 3);
    assert_eq!(params.padded_count, 4);
    assert_eq!(params.group_count, 1);
    assert_eq!(params.groups_word_offset, (3 * CANDIDATE_WORDS) as u32);
    assert_eq!(params.compact_stride, 1);
    assert_eq!(params.indirect_first_instance, 0);
    assert_eq!(params.mode, TransparentDispatchMode::SingleGroupUniform as u32);

    assert_eq!(
        build_draw_steps(&plan),
        vec![TransparentDrawStep {
            group_index: 0,
            slice: None,
            indirect_offset_bytes: 0,
            indirect_count: 1,
        }]
    );
}

#[test]
fn build_plan_and_draw_steps_cover_multi_mesh_interleaved_and_grouped_layer_order() {
    // Single group, distinct mesh spans -> SingleGroupMultiMesh.
    let mut multi_mesh = DrawLists::new();
    multi_mesh
        .transparent
        .push(transparent_cmd(1, 0, 1 << 32, 1 << 32, 6, 0, 0));
    multi_mesh
        .transparent
        .push(transparent_cmd(2, 1, 1 << 32, 1 << 32, 12, 0, 0));
    let plan_fi = build_transparent_plan_unpooled(&multi_mesh, None, true, 256).unwrap();
    assert_eq!(plan_fi.mode, TransparentDispatchMode::SingleGroupMultiMesh);
    assert!(!plan_fi.groups[0].uniform_mesh);
    assert_eq!(
        build_draw_steps(&plan_fi),
        vec![TransparentDrawStep {
            group_index: 0,
            slice: None,
            indirect_offset_bytes: 0,
            indirect_count: 2,
        }]
    );

    let plan_no_fi = build_transparent_plan_unpooled(&multi_mesh, None, false, 256).unwrap();
    assert_eq!(plan_no_fi.compact_stride, 16);
    assert_eq!(plan_no_fi.compacted_instance_slots, 32);
    assert_eq!(
        build_draw_steps(&plan_no_fi),
        vec![
            TransparentDrawStep {
                group_index: 0,
                slice: Some((0, 1)),
                indirect_offset_bytes: 0,
                indirect_count: 1,
            },
            TransparentDrawStep {
                group_index: 0,
                slice: Some((16, 1)),
                indirect_offset_bytes: INDIRECT_ARGS_STRIDE,
                indirect_count: 1,
            },
        ]
    );

    // Two groups within MAX_INTERLEAVED_SLOTS -> Interleaved.
    let mut interleaved = DrawLists::new();
    interleaved
        .transparent
        .push(transparent_cmd(1, 0, 1 << 32, 1 << 32, 6, 0, 0));
    interleaved.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(2, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(6, 2 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::from_bits(2 << 32).unwrap(),
        slot: 1,
        pipelines: Arc::from([GpuRenderPipelineId::from_bits(1 << 32).unwrap()]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 2),
        crossfade: false,
        instances: None,
    });
    let inter_plan = build_transparent_plan_unpooled(&interleaved, None, false, 256).unwrap();
    assert_eq!(inter_plan.mode, TransparentDispatchMode::Interleaved);
    assert_eq!(inter_plan.indirect_arg_count, 4);
    let inter_steps = build_draw_steps(&inter_plan);
    assert_eq!(inter_steps.len(), 4);
    assert_eq!(inter_steps[0].slice, Some((0, 1)));
    assert_eq!(inter_steps[1].slice, None);
    assert_eq!(inter_steps[2].slice, Some((16, 1)));
    assert_eq!(inter_steps[2].indirect_offset_bytes, 2 * INDIRECT_ARGS_STRIDE);

    // Many groups exceeding MAX_INTERLEAVED_SLOTS -> Grouped, mixing uniform and multi-mesh groups,
    // and verifying that an earlier command with sort_layer=2 is sorted AFTER sort_layer=0 groups!
    let mut grouped = DrawLists::new();
    for g in 0..24u64 {
        let bg_bits = (g + 1) << 32;
        let sort_layer = if g == 0 { 2 } else { 0 };
        for k in 0..22u32 {
            let index_count = if g == 2 && k == 1 { 18 } else { 6 };
            grouped.transparent.push(transparent_cmd(
                g as u32 * 30 + k,
                g as u32 * 30 + k,
                bg_bits,
                1 << 32,
                index_count,
                sort_layer,
                0,
            ));
        }
    }
    assert_eq!(grouped.transparent.len(), 528);
    let grouped_fi = build_transparent_plan_unpooled(&grouped, None, true, 256).unwrap();
    assert_eq!(grouped_fi.mode, TransparentDispatchMode::Grouped);
    // Original g=0 had sort_layer=2, so it moves to the final group slot (index 23);
    // g=1 becomes group 0 and g=2 becomes group 1.
    assert_eq!(
        grouped_fi.groups[0].key.material_bind_group,
        GpuBindGroupId::from_bits(2 << 32).unwrap()
    );
    assert_eq!(
        grouped_fi.groups[23].key.material_bind_group,
        GpuBindGroupId::from_bits(1 << 32).unwrap()
    );
    assert_eq!(grouped_fi.candidates[0].group_id, 23);
    assert_eq!(grouped_fi.candidates[22].group_id, 0);
    assert!(grouped_fi.groups[0].uniform_mesh);
    assert!(!grouped_fi.groups[1].uniform_mesh);
    assert_eq!(grouped_fi.groups[0].compact_offset, 0);
    assert_eq!(grouped_fi.groups[1].compact_offset, 22);
    assert_eq!(grouped_fi.groups[1].indirect_offset, 1);
    assert_eq!(grouped_fi.groups[2].indirect_offset, 23);

    let grouped_fi_steps = build_draw_steps(&grouped_fi);
    assert_eq!(grouped_fi_steps.len(), 24);
    assert_eq!(grouped_fi_steps[0].indirect_count, 1);
    assert_eq!(grouped_fi_steps[1].indirect_count, 22);
    assert_eq!(grouped_fi_steps[1].indirect_offset_bytes, INDIRECT_ARGS_STRIDE);

    let grouped_no_fi = build_transparent_plan_unpooled(&grouped, None, false, 256).unwrap();
    assert_eq!(grouped_no_fi.groups[0].compact_offset, 0);
    assert_eq!(grouped_no_fi.groups[0].compact_stride, 1);
    assert_eq!(grouped_no_fi.groups[1].compact_offset, 32);
    assert_eq!(grouped_no_fi.groups[1].compact_stride, 16);
    assert_eq!(grouped_no_fi.groups[2].compact_offset, align_up_u32(32 + 22 * 16, 16));

    let grouped_no_fi_steps = build_draw_steps(&grouped_no_fi);
    assert_eq!(
        grouped_no_fi_steps[0],
        TransparentDrawStep {
            group_index: 0,
            slice: Some((0, 22)),
            indirect_offset_bytes: 0,
            indirect_count: 1,
        }
    );
    assert_eq!(
        grouped_no_fi_steps[1],
        TransparentDrawStep {
            group_index: 1,
            slice: Some((32, 1)),
            indirect_offset_bytes: INDIRECT_ARGS_STRIDE,
            indirect_count: 1,
        }
    );
    assert_eq!(
        grouped_no_fi_steps[2],
        TransparentDrawStep {
            group_index: 1,
            slice: Some((48, 1)),
            indirect_offset_bytes: 2 * INDIRECT_ARGS_STRIDE,
            indirect_count: 1,
        }
    );
}

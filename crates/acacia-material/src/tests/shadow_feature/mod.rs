use super::*;

#[test]
fn shadow_feature_id() {
    let feature = ShadowFeature;
    assert_eq!(feature.id(), "acacia::shadow_csm");
}

#[test]
fn shadow_feature_produces_depth() {
    let feature = ShadowFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert_eq!(produces[0], PipelineSlot::Depth("shadow_atlas".into()));
}

#[test]
fn shadow_feature_requires_nothing() {
    let feature = ShadowFeature;
    assert!(feature.requires().is_empty());
}

#[test]
fn shadow_feature_builds_pass() {
    let feature = ShadowFeature;
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();
    feature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.resource_count(), 1);
}

#[test]
fn shadow_feature_is_active_by_default() {
    let feature = ShadowFeature;
    assert!(feature.is_active());
}

#[test]
fn frustum_corners_at_identity_are_finite() {
    let inv_vp = Mat4::IDENTITY;
    let corners = frustum_corners_world(inv_vp, 0.0, 1.0, glam::Vec2::ZERO);
    for corner in &corners {
        assert!(corner.x.is_finite());
        assert!(corner.y.is_finite());
        assert!(corner.z.is_finite());
    }
}

#[test]
fn view_depth_to_ndc_supports_each_camera_projection() {
    let near = 0.1;
    let far = 100.0;
    for projection in [
        glam::camera::rh::proj::directx::perspective(1.0, 1.0, near, far),
        glam::camera::rh::proj::directx::orthographic(-8.0, 8.0, -5.0, 5.0, near, far),
    ] {
        let ndc_near = view_depth_to_ndc(near, projection);
        let ndc_far = view_depth_to_ndc(far, projection);
        assert!((ndc_near - 0.0).abs() < 1e-5, "near NDC should be ~0: {ndc_near}");
        assert!((ndc_far - 1.0).abs() < 1e-5, "far NDC should be ~1: {ndc_far}");
    }
}

fn local_shadow_state() -> ShadowState {
    let mut state = ShadowState::default();
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        state.local_shadows.push(LocalShadowData {
            view_proj: Mat4::IDENTITY,
            world_position: Vec3::ZERO,
            viewport: [0, 0, 64, 64],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            light_index: 0,
            face_index,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 0,
            spot_array_index: 0,
        });
    }
    state.local_shadows.push(LocalShadowData {
        view_proj: Mat4::IDENTITY,
        world_position: Vec3::ZERO,
        viewport: [0, 0, 64, 64],
        uv_rect: [0.0; 4],
        light_index: 1,
        face_index: 0,
        kind: LocalShadowKind::Spot,
        point_cube_index: 0,
        spot_array_index: 0,
    });
    state
}

#[test]
fn outputs_draw_no_local_shadow_maps() {
    let mut world = World::new();
    world.insert_resource(local_shadow_state());
    world.insert_resource(MultiviewSupport(SPOT_MULTIVIEW_VIEWS));
    for _ in 0..2 {
        let mut graph = RenderGraph::new(64, 64);
        ShadowFeature.build(&mut graph, &world);
        let names: Vec<_> = (0..graph.pass_count())
            .map(|index| graph.pass(index).unwrap().name())
            .collect();
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with("shadow_point") && !name.starts_with("shadow_spot")),
            "{names:?}"
        );
    }
}

#[test]
fn the_frame_draws_local_shadow_layers_and_outputs_only_import_them() {
    let mut world = World::new();
    world.insert_resource(local_shadow_state());
    world.insert_resource(LocalShadowMaps {
        points: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        spots: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        ..Default::default()
    });
    let mut frame = RenderGraph::frame_scoped(64, 64);
    ShadowFeature.build_frame(&mut frame, &world);
    assert_eq!(frame.pass_count(), 7);
    assert!(frame.has_resource("shadow_point_cubes"));
    assert!(frame.has_resource("shadow_spot_array"));
    frame.compile().expect("imported local maps form a valid frame graph");
    for _ in 0..2 {
        let mut output = RenderGraph::new(64, 64);
        ShadowFeature.build(&mut output, &world);
        assert_eq!(output.pass_count(), 1);
        assert!(output.has_resource("shadow_point_cubes"));
        assert!(output.has_resource("shadow_spot_array"));
    }
}

#[test]
fn shadow_casters_capture_and_pipeline_selection_policies() {
    use crate::draw::{DrawCommand, MaterialPassBindGroups};
    use crate::material::AlphaMode;
    use crate::sort_key::SortKey;
    use acacia_core::{AssetId, MaterialPipelineKind};
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};
    use acacia_mesh::MeshVertexAttributes;
    use acacia_render3d::{GpuMesh, MaterialId};

    let make_cmd = |casts_shadows, material_passes, alpha_mode| DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(MaterialPassMask::SHADOW, GpuBindGroupId::PLACEHOLDER),
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode,
        pipeline_kind: MaterialPipelineKind::Lit,
        material_passes,
        casts_shadows,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
    };

    let mut casters = ShadowCasters::default();
    casters.capture(&make_cmd(false, MaterialPassMask::SHADOW, AlphaMode::Opaque));
    casters.capture(&make_cmd(true, MaterialPassMask::FORWARD, AlphaMode::Opaque));
    casters.capture(&make_cmd(true, MaterialPassMask::SHADOW, AlphaMode::Blend));
    assert!(casters.is_empty());

    casters.capture(&make_cmd(true, MaterialPassMask::SHADOW, AlphaMode::Opaque));
    assert!(!casters.is_empty());
    casters.clear();
    assert!(casters.is_empty());

    assert!(local_passes::uses_area_shadow_pipeline(LocalShadowKind::Area));
    assert!(!local_passes::uses_area_shadow_pipeline(LocalShadowKind::Spot));

    let prim = pipeline::depth_primitive_state();
    assert_eq!(prim.topology, acacia_rhi::PrimitiveTopology::TriangleList);
    assert_eq!(prim.front_face, acacia_core::FrontFace::Ccw);
    assert_eq!(prim.cull_mode, Some(acacia_rhi::Face::Front));

    let bias = pipeline::depth_bias_state(&ShadowConfig {
        depth_bias: 0.005,
        slope_bias: 1.5,
        ..Default::default()
    });
    assert_eq!(bias.constant, 5);
    assert_eq!(bias.slope_scale, 1.5);
}

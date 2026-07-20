use super::*;

#[test]
fn gpu_deferred_point_shadow_darkens_receiver() {
    // Hardware cube-array multiview path (runs for real on this Metal machine).
    run_deferred_point_shadow(true);
}

/// Fallback (single 2D shadow atlas) path of the point-shadow gate.
#[test]
fn gpu_deferred_point_shadow_darkens_receiver_fallback() {
    run_deferred_point_shadow(false);
}

fn run_deferred_point_shadow(cube_array: bool) {
    use acacia_material::shadow_feature::ShadowSamplingPaths;
    use acacia_material::{
        CameraUniformBuffer, CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes,
        GBufferFeature, GpuLight, LightBuffer, PbrMaterial, PbrPipelineRes, ShadowDepthPipelineRes,
        ShadowFeature,
    };
    use acacia_render::shadow::{
        compute_point_light_view_proj, compute_shadow_atlas_layout, shadow_tile_uv_rect,
        shadow_tile_viewport, LocalShadowData, LocalShadowKind, MultiviewSupport, ShadowConfig,
        ShadowState, POINT_SHADOW_FACE_COUNT,
    };
    use acacia_render::RenderTargetSettings;
    use glam::{Mat4, Vec3};

    let Some(gpu) = try_init_gpu() else { return };

    // The cube-array path is engaged on the multiview path; skip that run if the
    // device lacks multiview (the fallback run still gates the point-shadow path).
    if cube_array && !gpu.supports_multiview() {
        eprintln!("skipping cube-array point-shadow run: device lacks Features::MULTIVIEW");
        return;
    }

    let width = 128u32;
    let height = 128u32;
    let atlas_size = 1024u32;

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

    // ---- Camera3D: straight down at the origin ----
    let eye = Vec3::new(0.0, 12.0, 0.0);
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
    let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_position: eye.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    // ---- Pipelines ----
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let deferred_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let shadow_config = ShadowConfig {
        // No directional cascades in this gate; only the point light casts.
        cascade_count: 1,
        atlas_size,
        depth_bias: 0.0015,
        slope_bias: 1.5,
        normal_bias: 0.0,
        filter_radius: 1,
        ..ShadowConfig::default()
    };
    let shadow_pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        &shadow_config,
    );

    // ---- Geometry (world-space; identity model matrices) ----
    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );
    let mat_bg_layout = pbr_pipeline.material_bg_layout;

    let ground_mat = PbrMaterial {
        base_color: [0.8, 0.8, 0.8, 1.0],
        metallic: 0.0,
        roughness: 0.95,
        ..PbrMaterial::default()
    };
    let (_g_mat_buf, ground_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_o_mat_buf, occluder_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    let identity = Mat4::IDENTITY;
    let (_g_model_buf, ground_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );
    let (_o_model_buf, occluder_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );

    // Ground quad: XZ plane at y=0, normal +Y, CCW from above.
    let (ground_vd, ground_idx) = quad_vertex_data(
        [
            [-4.0, 0.0, 4.0],
            [4.0, 0.0, 4.0],
            [4.0, 0.0, -4.0],
            [-4.0, 0.0, -4.0],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    // Occluder quad at y=3, two-sided (front-face culling in the shadow pass
    // would otherwise drop a single flat quad facing the light).
    let (occ_vd, mut occ_idx) = quad_vertex_data(
        [
            [-0.6, 3.0, 0.6],
            [0.6, 3.0, 0.6],
            [0.6, 3.0, -0.6],
            [-0.6, 3.0, -0.6],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    occ_idx.extend_from_slice(&[0u32, 2, 1, 0, 3, 2]);

    let ground_vb = buffers.create_init(gpu, "ground_vb", &ground_vd, wgpu::BufferUsages::VERTEX);
    let ground_ib = buffers.create_init(
        gpu,
        "ground_ib",
        bytemuck::cast_slice::<u32, u8>(&ground_idx),
        wgpu::BufferUsages::INDEX,
    );
    let occ_vb = buffers.create_init(gpu, "occ_vb", &occ_vd, wgpu::BufferUsages::VERTEX);
    let occ_ib = buffers.create_init(
        gpu,
        "occ_ib",
        bytemuck::cast_slice::<u32, u8>(&occ_idx),
        wgpu::BufferUsages::INDEX,
    );

    let ground_mesh = acacia_render::GpuMesh {
        vertex_buffer: ground_vb,
        index_buffer: ground_ib,
        vertex_count: 4,
        index_count: 6,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };
    let occ_mesh = acacia_render::GpuMesh {
        vertex_buffer: occ_vb,
        index_buffer: occ_ib,
        vertex_count: 4,
        index_count: occ_idx.len() as u32,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    let gbuffer_passes = acacia_material::MaterialPassMask::GBUFFER;
    let occluder_passes =
        acacia_material::MaterialPassMask::GBUFFER.union(acacia_material::MaterialPassMask::SHADOW);

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: ground_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            gbuffer_passes,
            ground_mat_bg,
        ),
        model_bind_group: ground_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: gbuffer_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: occ_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            occluder_passes,
            occluder_mat_bg,
        ),
        model_bind_group: occluder_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: occluder_passes,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    // ---- Light: a point light above and to +X; shadow enabled (6 faces) ----
    let light_pos = Vec3::new(2.0, 6.0, 0.0);
    let light_range = 30.0;
    let point = GpuLight {
        position_range: [light_pos.x, light_pos.y, light_pos.z, light_range],
        direction_type: [0.0, 0.0, 0.0, 1.0],
        color_intensity: [1.0, 1.0, 1.0, 60.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    }
    .with_shadow_slot(0, POINT_SHADOW_FACE_COUNT);
    light_buffer.upload_lights(gpu, &buffers, &[point]);

    // ---- Shadow state: the point light's six faces ----
    // Cube path: full-layer viewport, cube index 0; the depth VPs are uploaded by
    // `upload_point_cube_view_projections` (cube-convention) below. Fallback
    // path: six atlas tiles with the atlas-convention face VPs.
    let layout = compute_shadow_atlas_layout(atlas_size, POINT_SHADOW_FACE_COUNT);
    let cube_resolution = acacia_material::point_cube_resolution(&shadow_config);
    let mut shadow_state = ShadowState::default();
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        let (viewport, uv_rect) = if cube_array {
            (
                [0, 0, cube_resolution, cube_resolution],
                [0.0, 0.0, 1.0, 1.0],
            )
        } else {
            (
                shadow_tile_viewport(layout, face_index),
                shadow_tile_uv_rect(layout, face_index),
            )
        };
        shadow_state.local_shadows.push(LocalShadowData {
            view_proj: compute_point_light_view_proj(light_pos, face_index, light_range),
            viewport,
            uv_rect,
            light_index: 0,
            face_index,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 0,
            spot_array_index: 0,
        });
    }

    if cube_array {
        shadow_pipeline.upload_point_cube_view_projections(
            gpu,
            &buffers,
            0,
            light_pos,
            light_range,
        );
    }
    shadow_pipeline.upload_shadow_uniforms(
        gpu,
        &buffers,
        &shadow_state,
        &shadow_config,
        ShadowSamplingPaths {
            cascade_array: false,
            point_cube_array: cube_array,
            spot_array: false,
        },
    );

    // ---- Imported textures: shadow atlas + HDR readback target ----
    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas",
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let hdr_output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "hdr",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: target_settings.hdr_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // ---- Resources + graph ----
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_pipeline);
    world.insert_resource(shadow_pipeline);
    world.insert_resource(shadow_config);
    world.insert_resource(shadow_state);
    world.insert_resource(draw_lists);
    // Build-time gate: `true` -> point faces render into `shadow_point_cubes`
    // (cube-array multiview passes); `false` -> faces tile the single atlas.
    world.insert_resource(MultiviewSupport(cube_array));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("hdr", hdr_output);
    GBufferFeature.build(&mut graph, &world);
    ShadowFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    // Prove the two runs take different code paths: the cube run emits a
    // dedicated `shadow_point_cube_0` (cube-array window) pass; the fallback run
    // does not (the six faces tile the single `shadow_csm`/`shadow_atlas` pass).
    {
        let compiled = graph.compile().expect("point shadow graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names.contains(&"shadow_point_cube_0"),
            cube_array,
            "cube_array={cube_array} should gate the shadow_point_cube_0 pass; got passes {names:?}"
        );
    }

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("deferred point shadow graph should execute");

    // ---- Readback + assertions ----
    let pixels = read_rgba16f_texture(gpu, &textures, hdr_output, width, height);
    let brightness = |x: u32, y: u32| -> f32 {
        let p = pixels[(y * width + x) as usize];
        (p[0] + p[1] + p[2]) / 3.0
    };

    // Camera3D is top-down over the origin at 128x128. The point light sits above
    // world x=+2; the occluder's shadow lands as a dark band centered near world
    // x=-2 -> screen column ~45 on the y=64 centerline. The lit sample sits on
    // clear, fully-lit ground near world x=+2 -> screen column ~82. Both columns
    // and the shadow's presence were confirmed from the rendered output, and the
    // band vanishes when the occluder does not cast (so this gate discriminates).
    let shadowed = brightness(45, 64);
    let lit = brightness(82, 64);

    // The lit receiver must be clearly lit but not saturated.
    assert!(
        lit > 0.2,
        "lit receiver pixel should be clearly lit, got {lit:.4}"
    );
    assert!(
        lit < 0.95,
        "lit receiver pixel should not be saturated, got {lit:.4}"
    );
    // The shadowed receiver must retain ambient light (not fully black) ...
    assert!(
        shadowed > 0.001,
        "shadowed receiver pixel should keep ambient light, got {shadowed:.4}"
    );
    // ... yet be far darker than the lit pixel. Require at least 3x to gate
    // against a broken point-shadow path (occluder not casting, or faces routed
    // to the wrong cube layer) while staying robust to filtering/precision noise.
    assert!(
        shadowed < lit * 0.33,
        "shadowed receiver pixel ({shadowed:.4}) must be much darker than the lit pixel ({lit:.4})"
    );
}

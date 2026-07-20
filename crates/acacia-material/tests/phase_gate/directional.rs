use super::*;

#[test]
fn gpu_deferred_directional_shadow_darkens_receiver() {
    // Multiview cascade-array path (runs for real on this Metal machine).
    run_deferred_directional_shadow(true);
}

/// Fallback (single 2D shadow atlas) path of the directional-shadow gate.
#[test]
fn gpu_deferred_directional_shadow_darkens_receiver_fallback() {
    run_deferred_directional_shadow(false);
}

fn run_deferred_directional_shadow(multiview: bool) {
    use acacia_material::shadow_feature::ShadowSamplingPaths;
    use acacia_material::{
        CameraUniformBuffer, CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes,
        GBufferFeature, GpuLight, LightBuffer, PbrMaterial, PbrPipelineRes, ShadowDepthPipelineRes,
        ShadowFeature,
    };
    use acacia_render::shadow::{CascadeData, MultiviewSupport, ShadowConfig, ShadowState};
    use acacia_render::RenderTargetSettings;
    use glam::{Mat4, Vec3, Vec4};

    let Some(gpu) = try_init_gpu() else { return };

    // The multiview path requires device support; skip that run if absent (the
    // fallback run still gates the deferred shadow path).
    if multiview && !gpu.supports_multiview() {
        eprintln!("skipping multiview shadow run: device lacks Features::MULTIVIEW");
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
        // Single cascade so the whole shadow atlas is one tile (uv_rect [0,0,1,1]).
        cascade_count: 1,
        atlas_size,
        // Small constant bias; geometry is well separated so acne is not a risk.
        depth_bias: 0.001,
        slope_bias: 1.0,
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

    // Mid-gray, fully rough, non-metal: maximizes diffuse response, kills
    // specular highlights so brightness reads cleanly as the lit/shadow signal.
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
    // Occluder quad: smaller, at y=2, same orientation, centered on the origin.
    // The shadow depth pipeline culls front faces (Face::Front), so a single
    // flat quad facing the light would be culled and cast no shadow. Emit both
    // windings to make the occluder two-sided: the back-facing triangles survive
    // front-face culling and write the atlas, while the camera still sees the
    // top (front) face in the gbuffer.
    let (occ_vd, mut occ_idx) = quad_vertex_data(
        [
            [-0.5, 2.0, 1.0],
            [0.5, 2.0, 1.0],
            [0.5, 2.0, -1.0],
            [-0.5, 2.0, -1.0],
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

    // Gbuffer + shadow passes consume `draw_lists.gbuffer`. Both surfaces write
    // the gbuffer; only the occluder casts a shadow (so it alone writes the
    // atlas, eliminating ground self-shadow ambiguity at the receiver).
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

    // ---- Light: directional, traveling (+1,-1,0); shadow enabled ----
    let light_dir = Vec3::new(1.0, -1.0, 0.0).normalize();
    let directional = GpuLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [light_dir.x, light_dir.y, light_dir.z, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 3.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    }
    .with_shadow_slot(0, 1);
    light_buffer.upload_lights(gpu, &buffers, &[directional]);

    // ---- Shadow state: one cascade whose ortho VP covers the whole scene ----
    // Mirrors the engine's `compute_cascade_view_proj` construction (look from a
    // point along -light_dir, then a tight orthographic AABB of the scene).
    let light_view = Mat4::look_at_rh(-light_dir * 50.0, Vec3::ZERO, Vec3::Y);
    let scene_pts = [
        Vec3::new(-4.0, 0.0, -4.0),
        Vec3::new(4.0, 0.0, -4.0),
        Vec3::new(-4.0, 0.0, 4.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(-0.5, 2.0, -1.0),
        Vec3::new(0.5, 2.0, 1.0),
        Vec3::new(-0.5, 2.0, 1.0),
        Vec3::new(0.5, 2.0, -1.0),
    ];
    let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in scene_pts {
        let v = (light_view * Vec4::new(p.x, p.y, p.z, 1.0)).truncate();
        min = min.min(v);
        max = max.max(v);
    }
    let light_proj = Mat4::orthographic_rh(
        min.x - 0.5,
        max.x + 0.5,
        min.y - 0.5,
        max.y + 0.5,
        -(max.z + 5.0),
        -(min.z - 5.0),
    );
    let light_vp = light_proj * light_view;

    let mut shadow_state = ShadowState {
        light_direction: light_dir,
        ..Default::default()
    };
    shadow_state.cascades.push(CascadeData {
        view_proj: light_vp,
        // Far split so cascade 0 is always selected for any receiver depth.
        split_depth: 1000.0,
        viewport: [0, 0, atlas_size, atlas_size],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
    });
    // `use_cascade_array` must match the path `ShadowFeature::build` will take
    // (driven by `MultiviewSupport` inserted below). On the multiview run the
    // cascade VP array is uploaded and the lit shader samples `shadow_cascades`;
    // on the fallback run cascades are tiled into `shadow_atlas`.
    // No point lights in this directional gate, so the point-cube path is off.
    shadow_pipeline.upload_shadow_uniforms(
        gpu,
        &buffers,
        &shadow_state,
        &shadow_config,
        ShadowSamplingPaths {
            cascade_array: multiview,
            point_cube_array: false,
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
    // Build-time gate: `true` -> multiview cascade-array path (allocates
    // `shadow_cascades` + a multiview pass); `false` -> single-atlas fallback.
    world.insert_resource(MultiviewSupport(multiview));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("hdr", hdr_output);
    GBufferFeature.build(&mut graph, &world);
    ShadowFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    // Prove the two runs take different code paths: the multiview run emits a
    // dedicated `shadow_cascades` (depth-array) pass; the fallback run does not
    // (cascades are tiled into the single `shadow_csm`/`shadow_atlas` pass).
    {
        let compiled = graph.compile().expect("shadow graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names.contains(&"shadow_cascades"),
            multiview,
            "multiview={multiview} should gate the shadow_cascades pass; got passes {names:?}"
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
        .expect("deferred shadow graph should execute");

    // ---- Readback + assertions ----
    let pixels = read_rgba16f_texture(gpu, &textures, hdr_output, width, height);
    // Light is white and the ground is gray, so total irradiance tracks evenly
    // across RGB; average the channels for a robust brightness scalar.
    let brightness = |x: u32, y: u32| -> f32 {
        let p = pixels[(y * width + x) as usize];
        (p[0] + p[1] + p[2]) / 3.0
    };

    // Sample pixels (camera is top-down over the origin at 128x128; the occluder
    // covers only screen center, so both samples see the receiver, not the
    // occluder). The occluder's shadow lands as a solid band near world x=2 ->
    // screen columns ~72..81 on the y=64 centerline; the lit sample sits on
    // clear ground near world x=-2. Both confirmed by the rendered output.
    let shadowed = brightness(76, 64);
    let lit = brightness(46, 64);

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
    // ... yet be far darker than the lit pixel. Measured: lit ~0.55, shadowed
    // ~0.02 (ambient only), a ~27x margin; require at least 3x to gate against
    // a broken shadow path while staying robust to filtering/precision noise.
    assert!(
        shadowed < lit * 0.33,
        "shadowed receiver pixel ({shadowed:.4}) must be much darker than the lit pixel ({lit:.4})"
    );
}

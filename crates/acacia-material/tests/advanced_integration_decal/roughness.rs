use super::*;

#[test]
fn decal_blends_roughness_by_coverage() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    let probe_world = view_proj * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let surface_ndc_z = (probe_world.z / probe_world.w).clamp(0.0, 1.0);

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let depth_handle = create_texture(
        gpu,
        &mut textures,
        "decal_mr_depth",
        width,
        height,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, surface_ndc_z);

    // Albedo + normal are part of the decal pass output set; the roughness
    // decal masks them off, but the attachments must still exist.
    let albedo_handle = create_texture(
        gpu,
        &mut textures,
        "decal_mr_albedo",
        width,
        height,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    upload_rgba8_uniform(
        gpu,
        &textures,
        albedo_handle,
        width,
        height,
        [10, 10, 10, 255],
    );

    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "decal_mr_normal",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    upload_rgba16f_uniform(
        gpu,
        &textures,
        normal_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 0.0],
    );

    // Base GBuffer: metallic byte = 200, roughness byte = 64 (~0.251). Both
    // are deliberately distinct so we can detect overwrite-vs-blend and an
    // accidental metallic write.
    const BASE_METALLIC: u8 = 200;
    const BASE_ROUGHNESS: u8 = 64;
    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "decal_mr_target",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    upload_rg8_uniform(
        gpu,
        &textures,
        mr_handle,
        width,
        height,
        [BASE_METALLIC, BASE_ROUGHNESS],
    );

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: [cam_pos.x, cam_pos.y, cam_pos.z],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Decal>("Decal");
    world.insert_resource(camera_ub);
    let _model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    world.insert_resource(RenderTargetSettings {
        sample_count: 1,
        ..Default::default()
    });

    let camera_entity = world.spawn();
    world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(
        camera_entity,
        GlobalTransform3D {
            position: cam_pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera_entity),
        is_main: true,
        target_texture: None,
    });

    // Decal material: roughness 0.9, coverage alpha 0.5 (carried in
    // base_color.a). Opaque alpha mode keeps the shader cutoff at 0.
    const DECAL_ROUGHNESS: f32 = 0.9;
    const COVERAGE: f32 = 0.5;
    let mut material_store = MaterialStore::new();
    let material_id = MaterialId(AssetId::new());
    material_store.insert(
        material_id,
        PbrMaterial {
            base_color: [1.0, 1.0, 1.0, COVERAGE],
            metallic: 1.0,
            roughness: DECAL_ROUGHNESS,
            ..Default::default()
        },
    );
    world.insert_resource(material_store);

    let decal_entity = world.spawn();
    world.add_component(
        decal_entity,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(1.0),
        },
    );
    world.add_component(
        decal_entity,
        Decal {
            material: material_id.0,
            enabled: true,
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::ROUGHNESS,
        },
    );

    let mut graph = RenderGraph::new(width, height);
    graph.set_color_load();
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("albedo", albedo_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    acacia_material::DecalFeature.build(&mut graph, &world);
    graph.set_output("metallic_roughness");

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
        .expect("decal graph should execute");

    let pixels = read_rg8_texture(gpu, &textures, mr_handle, width, height);
    let at = |x: u32, y: u32| pixels[(y * width + x) as usize];

    // Expected blended roughness in unorm bytes:
    //   g = COVERAGE * DECAL_ROUGHNESS + (1 - COVERAGE) * (BASE_ROUGHNESS/255)
    let expected_roughness =
        COVERAGE * DECAL_ROUGHNESS + (1.0 - COVERAGE) * (BASE_ROUGHNESS as f32 / 255.0);
    let expected_byte = (expected_roughness * 255.0).round() as i32;
    let decal_byte = (DECAL_ROUGHNESS * 255.0).round() as u8;

    // Corners: outside the decal projection volume, both channels unchanged.
    for (x, y) in [
        (1u32, 1u32),
        (width - 2, 1),
        (1, height - 2),
        (width - 2, height - 2),
    ] {
        let [m, r] = at(x, y);
        assert_eq!(
            [m, r],
            [BASE_METALLIC, BASE_ROUGHNESS],
            "corner ({x},{y}) outside the decal must keep base metallic/roughness"
        );
    }

    // The decal covers roughly an 11x11 central region. Every covered pixel
    // must show blended (strictly-between) roughness and untouched metallic.
    let mut blended = 0usize;
    for y in (height / 4)..(3 * height / 4) {
        for x in (width / 4)..(3 * width / 4) {
            let [m, r] = at(x, y);
            if [m, r] == [BASE_METALLIC, BASE_ROUGHNESS] {
                continue; // pixel not covered by the decal projection
            }
            blended += 1;
            assert_eq!(
                m, BASE_METALLIC,
                "metallic (R) must be unchanged at ({x},{y}) -- decal masks GREEN only, got {m}"
            );
            assert!(
                r > BASE_ROUGHNESS && r < decal_byte,
                "roughness at ({x},{y}) = {r} must be strictly between base {BASE_ROUGHNESS} \
                 and decal {decal_byte} (alpha-blend, not overwrite)"
            );
            assert!(
                (r as i32 - expected_byte).abs() <= 3,
                "roughness at ({x},{y}) = {r} must match the alpha-weighted blend \
                 (~{expected_byte}), not an overwrite to {decal_byte}"
            );
        }
    }
    assert!(
        blended >= 64,
        "expected the decal to blend roughly an 11x11 central region (>= 64 pixels), \
         but only {blended} pixels were modified"
    );

    // Center pixel sanity: clearly blended, metallic intact.
    let [center_m, center_r] = at(width / 2, height / 2);
    assert_eq!(center_m, BASE_METALLIC, "center metallic must be unchanged");
    assert!(
        center_r > BASE_ROUGHNESS && center_r < decal_byte,
        "center roughness {center_r} must be the blend between {BASE_ROUGHNESS} and {decal_byte}"
    );
}

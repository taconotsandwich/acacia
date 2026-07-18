use super::*;

#[test]
fn decal_modifies_albedo_inside_projection_volume() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    // Camera3D: right-handed, at z=5 looking at origin.
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    // Compute the NDC depth of a world-z=0 surface so the decal shader's
    // reconstruct_world_position recovers (x, y, 0) back from each pixel.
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
        "decal_depth_linear",
        width,
        height,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, surface_ndc_z);

    let background = [200u8, 50, 50, 255]; // dim red
    let albedo_handle = create_texture(
        gpu,
        &mut textures,
        "decal_albedo",
        width,
        height,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    upload_rgba8_uniform(gpu, &textures, albedo_handle, width, height, background);

    // normal + metallic_roughness are part of the decal pass output, but the
    // test does not assert on them. Provide handles with the right usage.
    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "decal_normal",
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

    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "decal_mr",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    upload_rg8_uniform(gpu, &textures, mr_handle, width, height, [0, 128]);

    // Camera3D uniforms + bind group.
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

    // World setup: insert resources the decal feature consults.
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

    // PBR material + decal entity.
    let mut material_store = MaterialStore::new();
    let material_id = MaterialId(AssetId::new());
    let decal_albedo_color = [50, 255, 50, 255]; // bright green
    material_store.insert(
        material_id,
        PbrMaterial {
            base_color: [
                decal_albedo_color[0] as f32 / 255.0,
                decal_albedo_color[1] as f32 / 255.0,
                decal_albedo_color[2] as f32 / 255.0,
                1.0,
            ],
            metallic: 0.0,
            roughness: 0.5,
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
            channels: DecalChannels::ALBEDO,
        },
    );

    // Build a graph with only the decals pass and the imported textures.
    // Preserve the pre-uploaded albedo (the graph defaults to clear-to-black).
    let mut graph = RenderGraph::new(width, height);
    graph.set_color_load();
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("albedo", albedo_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    acacia_material::DecalFeature.build(&mut graph, &world);
    graph.set_output("albedo");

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

    let pixels = read_rgba8_texture(gpu, &textures, albedo_handle, width, height);

    // Corner pixels: outside the decal projection volume, must equal the
    // background colour we uploaded.
    let corner_offsets = [
        (1u32, 1u32),
        (width - 2, 1),
        (1, height - 2),
        (width - 2, height - 2),
    ];
    for (x, y) in corner_offsets {
        let pixel = pixels[(y * width + x) as usize];
        assert_eq!(
            pixel, background,
            "corner pixel at ({x},{y}) should be unchanged background, got {pixel:?}"
        );
    }

    // The decal cube is centered at origin with scale 1, so its world-space
    // projection onto the z=0 plane covers (x, y) in [-0.5, 0.5]^2. With our
    // FOV (PI/3) and camera distance (5), the projected box covers roughly an
    // 11x11 region at the centre of the 64x64 viewport. Count modified pixels
    // inside the central quadrant and require a non-trivial number to differ
    // from the background.
    let mut modified = 0usize;
    for y in (height / 4)..(3 * height / 4) {
        for x in (width / 4)..(3 * width / 4) {
            if pixels[(y * width + x) as usize] != background {
                modified += 1;
            }
        }
    }
    assert!(
        modified >= 64,
        "expected the decal to overwrite roughly an 11x11 central region (>= 64 pixels), \
         but only {modified} pixels were modified"
    );

    // Verify the decal pixel color actually contains the expected green
    // channel (the decal's base color G ≈ 255). Pick the center pixel.
    let center_pixel = pixels[((height / 2) * width + width / 2) as usize];
    assert!(
        center_pixel != background,
        "center pixel should have been modified by the decal"
    );
    assert!(
        center_pixel[1] > 100,
        "center pixel should show the decal's green base colour, got {center_pixel:?}"
    );
}

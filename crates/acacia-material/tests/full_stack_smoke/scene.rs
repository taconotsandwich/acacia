use super::*;

#[ignore = "GPU-specific composite output; SSIM baseline only valid for the dev machine"]
#[test]
fn full_stack_pbr_scene_ssim_snapshot() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings {
        sample_count: 1,
        ..RenderTargetSettings::default()
    };

    // --- Camera3D + transform ----------------------------------------------------
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let cam_rot = Quat::IDENTITY;
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
    let view_proj = proj * view;
    let probe_world = view_proj * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let surface_ndc_z = (probe_world.z / probe_world.w).clamp(0.0, 1.0);

    // --- Camera3D uniform buffer + bind group ------------------------------------
    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: cam_pos.to_array(),
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    // --- Instance buffer + pipeline resources for the deferred path -----------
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
    let deferred_lighting_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let fullscreen_pipeline = FullscreenPipelineRes::new(gpu);

    // --- Single directional light --------------------------------------------
    // spot_angles.z = -1.0 disables shadow sampling for deferred_lighting; the
    // volumetric_scatter shader's surrogate fixture handles its own light data.
    let dir = Vec3::new(-0.3, -1.0, -0.2).normalize();
    let lights = [GpuLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [dir.x, dir.y, dir.z, 0.0],
        color_intensity: [1.0, 0.92, 0.85, 4.0],
        spot_angles: [0.0, 0.0, -1.0, 0.0],
    }];
    light_buffer.upload_lights(gpu, &buffers, &lights);

    // --- Shadow atlas (cleared to depth=1.0 → no shadowing) --------------------
    let shadow_atlas = textures.create(
        gpu,
        &TextureDescriptor {
            label: "smoke_shadow_atlas",
            size: wgpu::Extent3d {
                width: SHADOW_ATLAS_PX,
                height: SHADOW_ATLAS_PX,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let shadow_atlas_view = textures
        .view(shadow_atlas)
        .expect("shadow atlas view")
        .clone();
    {
        let mut atlas_encoder =
            gpu.device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("smoke_shadow_atlas_clear"),
                });
        let _ = atlas_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("smoke_shadow_atlas_clear_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &shadow_atlas_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        gpu.submit(atlas_encoder.finish());
    }

    let shadow_uniform_bytes = build_shadow_uniform_bytes(view_proj);
    let shadow_uniform_handle = buffers.create(
        gpu,
        &acacia_gpu::BufferDescriptor {
            label: "smoke_shadow_uniforms",
            size: SHADOW_UNIFORMS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        },
    );
    buffers
        .write(gpu, shadow_uniform_handle, 0, &shadow_uniform_bytes)
        .expect("write shadow uniforms");

    // --- Skybox cube + IBL resources -------------------------------------------
    //
    // The BRDF LUT and prefiltered cube are constructed via real GPU compute
    // dispatches (the same code paths that production startup runs) and then
    // inserted into the world so deferred_lighting picks them up and routes
    // through the shadow+IBL pipeline variant.
    //
    // Note: the IBL-enabled deferred lighting pipeline layout needs 7 bind
    // groups (IBL lives at group 6). This commit bumps `GpuDevice::required_limits`
    // from `max_bind_groups = 6` to `7` so that pipeline layout actually
    // validates on every wgpu backend; without that fix the deferred lighting
    // IBL shader module fails to create with `group index 6 exceeds the
    // max_bind_groups limit of 6`. See the report for details.
    let (skybox_cube_handle, skybox_cube_view) = build_skybox_cube(gpu, &mut textures);
    let ibl_brdf = IblBrdfLut::new(gpu);
    let ibl_prefilter = IblPrefilteredEnv::build_from(gpu, &skybox_cube_view);
    let ibl_irradiance = IblDiffuseIrradiance::build_from(gpu, &skybox_cube_view);

    let skybox_pipeline = SkyboxPipelineRes::new(
        gpu,
        bind_groups.get_layout(camera_ub.layout).unwrap(),
        &skybox_cube_view,
        1.0,
        &target_settings,
    );

    // --- Pre-filled GBuffer ----------------------------------------------------
    let gbuffer = upload_gbuffer(gpu, &mut textures, width, height, surface_ndc_z);

    // --- Final swap-chain output -----------------------------------------------
    let swapchain = textures.create(
        gpu,
        &TextureDescriptor {
            label: "smoke_swapchain",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // --- World population ------------------------------------------------------
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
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
        acacia_ecs::GlobalTransform3D {
            position: cam_pos,
            rotation: cam_rot,
            scale: Vec3::ONE,
        },
    );
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_lighting_pipeline);
    world.insert_resource(fullscreen_pipeline);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    // Empty draw lists — the GBuffer pass is a no-op since we import pre-filled
    // GBuffer textures. The deferred_lighting pass still runs a fullscreen
    // triangle that reads the imported albedo / normal / metallic_roughness /
    // emissive textures.
    world.insert_resource(acacia_material::DrawLists::new());
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
    world.insert_resource(ibl_brdf);
    world.insert_resource(ibl_prefilter);
    world.insert_resource(ibl_irradiance);
    world.insert_resource(Skybox {
        cubemap: skybox_cube_handle,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(skybox_pipeline);
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_skybox: false,
    });

    // --- Build the full advanced graph -----------------------------------------
    //
    // Mirrors `snapshot_render_graph_topology.rs::build_full_advanced_graph`
    // exactly, except we import pre-filled GBuffer + shadow_atlas textures and
    // run for real on the GPU.
    let mut app = App::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(DeferredLightingFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    app.add_resource(pipeline);
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            decals: true,
        },
    ));
    {
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        let lighting = pipeline
            .feature_index("acacia::deferred_lighting")
            .expect("full-stack pipeline has deferred lighting");
        pipeline.insert_feature(
            lighting,
            Box::new(VolumetricFeature::with_config(VolumetricConfig::default())),
        );
    }

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("albedo", gbuffer.albedo);
    graph.import_texture("normal", gbuffer.normal);
    graph.import_texture("metallic_roughness", gbuffer.metallic_roughness);
    graph.import_texture("emissive", gbuffer.emissive);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("swapchain", swapchain);
    graph.set_color_load();

    // Producer for light_buffer so volumetric_scatter has something to read.
    // We populate the buffer via the queue once the graph allocates it.
    let light_bytes = build_directional_light_bytes([-0.3, -1.0, -0.2], [1.0, 0.92, 0.85, 4.0]);
    graph.add_compute_pass("light_cull", move |b| {
        b.write_buffer(
            "light_buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            LIGHT_BUFFER_BYTES as u64,
        );
        b.set_compute_execute(move |_ctx, res| {
            let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                return;
            };
            let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                return;
            };
            let _ = res.buffers.write(res.gpu, lb_handle, 0, &light_bytes);
        });
    });

    // GBuffer is pre-filled; we still need a pass that "produces" the slots so
    // the graph compiler accepts the data dependencies. A no-op render pass
    // writing to the imported textures keeps the topology identical to the
    // production graph without re-running real GBuffer GPU work.
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
        b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", target_settings.depth_format);
        b.set_execute_with_world(|_ctx, _world, _res| {
            // No-op: the imported textures already hold the fixture contents.
        });
    });

    let pipeline = app.world.resource::<RenderPipeline>();
    pipeline.build_graph(&mut graph, &world);

    graph.set_output("swapchain");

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
        .expect("full-stack render graph should execute");

    // --- Readback + SSIM compare ----------------------------------------------
    let actual = read_rgba8_as_rgb(gpu, &textures, swapchain, width, height);

    let baseline_path: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
        .join("full_stack_smoke__pbr_scene.png");

    if !baseline_path.exists() {
        actual
            .save(&baseline_path)
            .expect("write fresh full-stack smoke baseline PNG");
        panic!(
            "wrote new full-stack baseline at {}; review the image and re-run the test to confirm",
            baseline_path.display()
        );
    }

    let baseline = image::open(&baseline_path)
        .unwrap_or_else(|e| panic!("read baseline {}: {e}", baseline_path.display()))
        .into_rgb8();
    assert_eq!(
        baseline.dimensions(),
        actual.dimensions(),
        "baseline {} dimensions {:?} do not match actual {:?}",
        baseline_path.display(),
        baseline.dimensions(),
        actual.dimensions(),
    );

    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &baseline, &actual)
            .expect("MSSIM compare on equal-size RgbImages");

    eprintln!(
        "full_stack_smoke MSSIM score = {:.6} (threshold {:.6})",
        similarity.score, SSIM_THRESHOLD
    );

    assert!(
        similarity.score >= SSIM_THRESHOLD,
        "full-stack smoke MSSIM score {:.6} fell below threshold {:.6} (baseline: {})",
        similarity.score,
        SSIM_THRESHOLD,
        baseline_path.display(),
    );
}

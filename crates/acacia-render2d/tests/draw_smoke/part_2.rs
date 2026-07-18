#[test]
fn single_sprite_renders_centre_pixel_non_black() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    let shader = compile_sprite_shader(device);
    let view_bgl = acacia_render2d::view_bind_group_layout(device);
    let atlas_bgl = acacia_render2d::atlas_bind_group_layout(device);
    let pipeline = create_sprite_pipeline(
        device,
        &shader,
        &view_bgl,
        &atlas_bgl,
        None,
        SpritePipelineDescriptor {
            color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
            sample_count: 1,
            alpha_mode: AlphaMode::Premultiplied,
            lit: false,
        },
    );

    let (target, target_view) = make_target(device);
    let (atlas_view, sampler) = make_atlas(device, queue, "smoke_atlas_red", [255, 0, 0, 255]);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("smoke_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("smoke_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    // 0.8 world units across, centered → covers ~40% of the 32x32 target.
    let instance = make_instance(0.0, 0.0, 0.8);
    let instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("smoke_instance_vb"),
        contents: cast_slice(&[instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });

    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("smoke_view_uniform"),
        contents: cast_slice(&[identity_view_uniform()]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("smoke_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("smoke_atlas_bg"),
        layout: &atlas_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("smoke_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("smoke_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &view_bg, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.set_vertex_buffer(0, quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_vb.slice(..));
        pass.set_index_buffer(quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);
    }
    gpu.submit(encoder.finish());

    let pixels = readback_pixels(gpu, &target);
    let center = pixel_at(&pixels, TARGET_W / 2, TARGET_H / 2);
    assert!(
        center[0] > 200 && center[1] < 64 && center[2] < 64 && center[3] > 200,
        "centre pixel = {center:?}; expected near (255, 0, 0, 255)"
    );
    let corner = pixel_at(&pixels, 0, 0);
    assert_eq!(
        corner,
        [0, 0, 0, 255],
        "top-left corner must be the clear colour"
    );
}

#[test]
fn single_sprite_preserves_midtones_on_non_srgb_target() {
    let Some(gpu) = try_init_gpu() else { return };

    let center =
        render_single_sprite_center_pixel(gpu, wgpu::TextureFormat::Rgba8Unorm, [128, 64, 32, 255]);

    assert!(
        (center[0] as i16 - 128).abs() <= 3
            && (center[1] as i16 - 64).abs() <= 3
            && (center[2] as i16 - 32).abs() <= 3
            && center[3] > 250,
        "centre pixel = {center:?}; expected preserved sRGB midtones"
    );
}

#[test]
fn two_sprites_two_atlases_render_to_separate_halves() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    let shader = compile_sprite_shader(device);
    let view_bgl = acacia_render2d::view_bind_group_layout(device);
    let atlas_bgl = acacia_render2d::atlas_bind_group_layout(device);
    let pipeline = create_sprite_pipeline(
        device,
        &shader,
        &view_bgl,
        &atlas_bgl,
        None,
        SpritePipelineDescriptor {
            color_format: wgpu::TextureFormat::Rgba8UnormSrgb,
            sample_count: 1,
            alpha_mode: AlphaMode::Premultiplied,
            lit: false,
        },
    );

    let (target, target_view) = make_target(device);
    let (red_view, red_sampler) = make_atlas(device, queue, "atlas_red", [255, 0, 0, 255]);
    let (blue_view, blue_sampler) = make_atlas(device, queue, "atlas_blue", [0, 0, 255, 255]);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("multi_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("multi_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    // Each sprite: 0.4 world units across (scale = 0.4) → covers ~13 of the
    // 32 pixels horizontally. Left sprite centred at world x=-0.5, right
    // sprite at x=+0.5. With identity view-projection, world maps directly
    // to NDC, so the left-half region around pixel x=8 is red and the
    // right-half around x=24 is blue.
    let red_instance = make_instance(-0.5, 0.0, 0.4);
    let blue_instance = make_instance(0.5, 0.0, 0.4);
    let red_instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("multi_red_instance_vb"),
        contents: cast_slice(&[red_instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let blue_instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("multi_blue_instance_vb"),
        contents: cast_slice(&[blue_instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });

    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("multi_view_uniform"),
        contents: cast_slice(&[identity_view_uniform()]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("multi_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let red_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("multi_red_bg"),
        layout: &atlas_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&red_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&red_sampler),
            },
        ],
    });
    let blue_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("multi_blue_bg"),
        layout: &atlas_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&blue_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&blue_sampler),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("multi_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("multi_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &view_bg, &[]);
        pass.set_vertex_buffer(0, quad_vb.slice(..));
        pass.set_index_buffer(quad_ib.slice(..), wgpu::IndexFormat::Uint16);

        // Batch 1: red atlas.
        pass.set_bind_group(1, &red_bg, &[]);
        pass.set_vertex_buffer(1, red_instance_vb.slice(..));
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);

        // Batch 2: blue atlas, instance buffer rebound.
        pass.set_bind_group(1, &blue_bg, &[]);
        pass.set_vertex_buffer(1, blue_instance_vb.slice(..));
        pass.draw_indexed(0..UNIT_QUAD_INDICES.len() as u32, 0, 0..1);
    }
    gpu.submit(encoder.finish());

    let pixels = readback_pixels(gpu, &target);

    // Left half centre: red sprite.
    let left = pixel_at(&pixels, 8, TARGET_H / 2);
    assert!(
        left[0] > 200 && left[1] < 64 && left[2] < 64 && left[3] > 200,
        "left-half pixel = {left:?}; expected near (255, 0, 0, 255)"
    );

    // Right half centre: blue sprite.
    let right = pixel_at(&pixels, 24, TARGET_H / 2);
    assert!(
        right[2] > 200 && right[0] < 64 && right[1] < 64 && right[3] > 200,
        "right-half pixel = {right:?}; expected near (0, 0, 255, 255)"
    );

    // The gap between the two sprites (around x=16) and the corners should
    // both be the black clear colour — confirms no cross-bleed.
    let mid = pixel_at(&pixels, TARGET_W / 2, TARGET_H / 2);
    assert_eq!(
        mid,
        [0, 0, 0, 255],
        "centre gap must remain the clear colour"
    );
    let corner = pixel_at(&pixels, 0, 0);
    assert_eq!(
        corner,
        [0, 0, 0, 255],
        "corner must remain the clear colour"
    );
}


#[test]
fn rotated_sprite_swaps_top_to_left_and_bottom_to_right() {
    // Atlas: 4×4 with the top two rows red, bottom two rows blue. After a
    // 90° CCW world-space rotation (Y-up: R(+90°) maps +Y -> -X), the
    // texture's top half (red) swings to the *left* side of the screen and the
    // bottom half (blue) to the *right* side. This depends on wgpu's
    // clip→framebuffer Y flip and the sprite shader's V-inversion (world
    // +Y-up vs atlas +Y-down, matching tilemap.wgsl) together — a sign error
    // in either would visibly swap colours.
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

    // Build the asymmetric 4×4 atlas.
    let mut pixels = [0u8; 64];
    for row in 0..4 {
        let color = if row < 2 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        for col in 0..4 {
            let off = (row * 4 + col) * 4;
            pixels[off..off + 4].copy_from_slice(&color);
        }
    }
    let (atlas_view, sampler) = make_atlas_from_pixels(
        device,
        queue,
        "atlas_red_top_blue_bottom",
        &pixels,
        wgpu::FilterMode::Nearest,
    );

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rot_quad_vb"),
        contents: cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rot_quad_ib"),
        contents: cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    // 0.8 world units across, centered, 90° CCW rotation.
    let instance = make_instance_rotated(0.0, 0.0, 0.8, std::f32::consts::FRAC_PI_2);
    let instance_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rot_instance_vb"),
        contents: cast_slice(&[instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });

    let view_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rot_view_uniform"),
        contents: cast_slice(&[identity_view_uniform()]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let view_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rot_view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    });
    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rot_atlas_bg"),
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
        label: Some("rot_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rot_pass"),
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

    let pixels_out = readback_pixels(gpu, &target);

    // Sprite covers world [-0.4, 0.4]² which is pixel x ∈ [9.6, 22.4]. With
    // identity view-projection, pixel-centre NDC x equals world x, so
    // pixel (20, ...) sits at NDC x = (20.5/32)*2 - 1 ≈ +0.28 = world x ≈
    // +0.28 — comfortably inside the sprite's right edge at world +0.4.
    //
    // After 90° CCW rotation, the texture's *bottom* half (blue) covers the
    // *right* side of the screen.
    let right = pixel_at(&pixels_out, 20, TARGET_H / 2);
    assert!(
        right[2] > 200 && right[0] < 64 && right[1] < 64,
        "right-of-centre pixel after CCW rotation = {right:?}; expected blue"
    );

    // The texture's *top* half (red) covers the *left* side of the
    // screen (pixel 11 ≈ world x = -0.28, inside the left edge at -0.4).
    let left = pixel_at(&pixels_out, 11, TARGET_H / 2);
    assert!(
        left[0] > 200 && left[1] < 64 && left[2] < 64,
        "left-of-centre pixel after CCW rotation = {left:?}; expected red"
    );

    // Corner is outside the rotated quad (sprite covers world [-0.4, 0.4]²
    // and corners are at world [-1, 1]) — must remain the clear colour.
    let corner = pixel_at(&pixels_out, 0, 0);
    assert_eq!(
        corner,
        [0, 0, 0, 255],
        "corner must remain the clear colour"
    );
}

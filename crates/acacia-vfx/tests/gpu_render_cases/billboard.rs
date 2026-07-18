/// The persistent GPU objects shared across every rendered frame: the real
/// billboard pipeline, the unit quad VBO/IBO, the per-frame view uniform buffer
/// with its bind group, and the default white texture bind group. Built once
/// and reused, mirroring how `VfxRenderResources` caches these in production.
struct BillboardGpu {
    pipeline: wgpu::RenderPipeline,
    quad_vb: wgpu::Buffer,
    quad_ib: wgpu::Buffer,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
}

/// Render one frame with the given view uniform and a single red billboard at
/// the world origin, then read the color target back as RGBA8.
fn render_red_billboard(gpu: &GpuDevice, res: &BillboardGpu, uniform: &VfxViewUniform) -> Frame {
    let device = gpu.device();
    let queue = gpu.queue();

    // Upload the view uniform for this frame.
    queue.write_buffer(&res.view_buffer, 0, bytemuck::bytes_of(uniform));

    // One big opaque-red billboard at the origin. size 2.0 is large enough to
    // cover the center of the framebuffer from eye distance ~4-5 with a 60deg
    // vertical FOV, but small enough that the corners stay background.
    let instance = ParticleInstance3D {
        position: [0.0, 0.0, 0.0],
        size: 2.0,
        color: instance::pack_color(Vec4::new(1.0, 0.0, 0.0, 1.0)),
        rotation: 0.0,
        uv_rect: instance::FULL_UV_RECT,
    };
    let instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.instance_buf"),
        contents: bytemuck::bytes_of(&instance),
        usage: wgpu::BufferUsages::VERTEX,
    });

    // Offscreen color + depth targets.
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.vfx.color_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.vfx.depth_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.vfx.render_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test.vfx.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Opaque black background.
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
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

        pass.set_pipeline(&res.pipeline);
        pass.set_vertex_buffer(0, res.quad_vb.slice(..));
        pass.set_vertex_buffer(1, instance_buf.slice(..));
        pass.set_index_buffer(res.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_bind_group(0, &res.view_bind_group, &[]);
        pass.set_bind_group(1, &res.texture_bind_group, &[]);
        pass.draw_indexed(0..6, 0, 0..1);
    }

    // Copy color target -> mappable staging buffer (rows already 256-aligned).
    let bytes_per_row = SIZE * 4;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.vfx.readback"),
        size: (bytes_per_row * SIZE) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(SIZE),
            },
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();

    let mut pixels = Vec::with_capacity((SIZE * SIZE) as usize);
    for chunk in data.chunks_exact(4) {
        pixels.push(Rgba {
            r: chunk[0],
            g: chunk[1],
            b: chunk[2],
            a: chunk[3],
        });
    }
    Frame { pixels }
}

/// Write a decoded frame to a PNG for human inspection. Returns the path.
fn write_png(frame: &Frame) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("artifacts");
    std::fs::create_dir_all(&dir).expect("create artifacts dir");
    let path = dir.join("billboard_render.png");

    let mut buf = image::RgbaImage::new(SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = frame.at(x, y);
            buf.put_pixel(x, y, image::Rgba([p.r, p.g, p.b, p.a]));
        }
    }
    buf.save(&path).expect("write billboard_render.png");
    path
}

// ---------------------------------------------------------------------------
// The test
// ---------------------------------------------------------------------------

#[test]
fn billboard_renders_red_quad_and_faces_camera_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    // Build the real billboard pipeline + bind groups (mirrors render.rs).
    let shader = billboard_shader(device);
    let view_bgl = view_bgl(device);
    let texture_bgl = texture_bgl(device);
    let pipeline = create_pipeline(device, &shader, &view_bgl, &texture_bgl);

    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.unit_quad_vb"),
        contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.vfx.unit_quad_ib"),
        contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
        usage: wgpu::BufferUsages::INDEX,
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("test.vfx.sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let (_white_view, texture_bind_group) =
        default_white_texture(device, gpu.queue(), &texture_bgl, &sampler);

    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.vfx.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.vfx.view_bg"),
        layout: &view_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });

    let res = BillboardGpu {
        pipeline,
        quad_vb,
        quad_ib,
        view_buffer,
        view_bind_group,
        texture_bind_group,
    };

    let camera = test_camera();

    // --- Frame 1: camera on +Z looking at the origin ---------------------
    let xf_front = camera_looking_at_origin(Vec3::new(0.0, 0.0, 5.0));
    let uniform_front = build_view_uniform(&camera, &xf_front, 0.0);
    let frame = render_red_billboard(gpu, &res, &uniform_front);

    // Write the artifact before asserting, so a failing run still leaves an
    // image to inspect.
    let png_path = write_png(&frame);
    eprintln!("billboard render artifact: {}", png_path.display());

    let total = (SIZE * SIZE) as usize;

    // (a) Center pixel is the particle color: red dominant, clearly above
    //     green/blue, opaque, and not the cleared black background.
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        center.r > 180,
        "center pixel red channel must be high (got {center:?})"
    );
    assert!(
        center.r as i32 - center.g as i32 > 120 && center.r as i32 - center.b as i32 > 120,
        "center pixel red must clearly dominate green/blue (got {center:?})"
    );
    assert!(
        center.a > 200,
        "center pixel must be opaque (got {center:?})"
    );

    // (b) A corner pixel is still the cleared black background (the quad is a
    //     centered billboard, not full-screen).
    let corner = frame.at(2, 2);
    assert!(
        corner.r < 40 && corner.g < 40 && corner.b < 40,
        "corner pixel must remain background black (got {corner:?})"
    );

    // (c) The red footprint is a substantial fraction of the image, but NOT
    //     nearly the whole frame: bounds the rendered billboard size.
    let red = frame.red_pixel_count();
    let frac = red as f64 / total as f64;
    assert!(
        frac > 0.05,
        "red footprint too small: {red}/{total} = {frac:.3} (billboard did not render?)"
    );
    assert!(
        frac < 0.90,
        "red footprint nearly full-screen: {red}/{total} = {frac:.3} (quad is not a centered billboard?)"
    );

    // The footprint should be centered around the framebuffer middle.
    let (cx, cy) = frame.red_centroid().expect("some red pixels");
    let mid = SIZE as f32 / 2.0;
    assert!(
        (cx - mid).abs() < 12.0 && (cy - mid).abs() < 12.0,
        "red footprint must be centered: centroid ({cx:.1}, {cy:.1}), want ~({mid}, {mid})"
    );

    // --- Frame 2: camera-facing check from a different angle -------------
    // Move the camera off-axis but keep it aimed at the origin. A camera-facing
    // billboard still presents flat to the viewer, so the center stays covered
    // by the particle color and the footprint stays centered. A world-aligned
    // quad (one fixed in world space) would foreshorten and shrink/vanish from
    // this oblique angle.
    let xf_angled = camera_looking_at_origin(Vec3::new(3.0, 0.0, 4.0));
    let uniform_angled = build_view_uniform(&camera, &xf_angled, 0.0);
    let frame2 = render_red_billboard(gpu, &res, &uniform_angled);

    let center2 = frame2.at(SIZE / 2, SIZE / 2);
    assert!(
        center2.r > 180 && (center2.r as i32 - center2.g as i32) > 120,
        "from a rotated camera the billboard center must still be red (got {center2:?})"
    );
    let red2 = frame2.red_pixel_count();
    let frac2 = red2 as f64 / total as f64;
    assert!(
        frac2 > 0.05,
        "camera-facing billboard footprint too small from angle: {red2}/{total} = {frac2:.3}"
    );
    let (cx2, cy2) = frame2.red_centroid().expect("some red pixels from angle");
    assert!(
        (cx2 - mid).abs() < 16.0 && (cy2 - mid).abs() < 16.0,
        "camera-facing footprint must stay centered from angle: centroid ({cx2:.1}, {cy2:.1})"
    );

    eprintln!(
        "billboard_renders_red_quad_and_faces_camera_on_gpu: ran on {:?}; \
         frame1 center={:?} red_frac={:.3} centroid=({:.1},{:.1}); \
         frame2 center={:?} red_frac={:.3} centroid=({:.1},{:.1})",
        gpu.adapter_info().backend,
        (center.r, center.g, center.b, center.a),
        frac,
        cx,
        cy,
        (center2.r, center2.g, center2.b, center2.a),
        frac2,
        cx2,
        cy2,
    );
}

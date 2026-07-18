// ---------------------------------------------------------------------------
// Render + readback (mirrors the production VfxGpuRenderFeature draw)
// ---------------------------------------------------------------------------

/// Persistent GPU draw objects, built once: the production billboard pipeline and
/// the per-frame view uniform buffer + its `@group(0)` bind group. The view bind
/// group uses the pipeline's own `view_layout` — byte-identical to the layout the
/// CPU billboard's `VfxViewBuffer` uses in production.
struct DrawState {
    billboard: VfxGpuBillboardPipeline,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
}

/// Render one frame of `buffers`'s GPU particles through the indirect billboard
/// draw with the given view uniform, then read the color target back as RGBA8.
/// This mirrors `VfxGpuRenderFeature::build`'s execute body exactly: bind the
/// pipeline + unit quad + shared view bind group, build the per-emitter
/// `@group(1)` storage bind group (particles = `read_write().1`, alive_indices),
/// and `draw_indexed_indirect(&indirect_args, 0)`.
fn render_gpu_billboards(
    gpu: &GpuDevice,
    draw: &DrawState,
    buffers: &ParticleGpuBuffers,
    uniform: &VfxViewUniform,
) -> Frame {
    let device = gpu.device();
    let queue = gpu.queue();

    // Upload the view uniform for this frame (the shared camera basis).
    queue.write_buffer(&draw.view_buffer, 0, bytemuck::bytes_of(uniform));

    // The per-emitter @group(1): the IN-PLACE particle buffer the compute path
    // wrote (read_write().1) + the compacted alive-slot list.
    let storage_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.storage_bg"),
        layout: &draw.billboard.storage_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buffers.read_write().1.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: buffers.alive_indices.as_entire_binding(),
            },
        ],
    });

    // Offscreen color + depth targets.
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.gpu_bb.color_target"),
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
        label: Some("test.gpu_bb.depth_target"),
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
        label: Some("test.gpu_bb.render_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test.gpu_bb.render_pass"),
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

        pass.set_pipeline(&draw.billboard.pipeline);
        pass.set_vertex_buffer(0, draw.billboard.quad_vertex_buffer.slice(..));
        pass.set_index_buffer(
            draw.billboard.quad_index_buffer.slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.set_bind_group(0, &draw.view_bind_group, &[]);
        pass.set_bind_group(1, &storage_bg, &[]);
        // The indirect draw: 6 quad indices, `instance_count` (the GPU-written
        // alive count) instances, each pulled from the storage buffers.
        pass.draw_indexed_indirect(&buffers.indirect_args, 0);
    }

    // Copy color target -> mappable staging buffer (rows already 256-aligned).
    let bytes_per_row = SIZE * 4;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.readback"),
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
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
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

/// Write a decoded frame to a PNG for human inspection. Returns the path. The
/// `tests/artifacts/` dir is gitignored (regenerated by the GPU render tests).
fn write_png(frame: &Frame) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("artifacts");
    std::fs::create_dir_all(&dir).expect("create artifacts dir");
    let path = dir.join("gpu_billboard_render.png");
    let mut buf = image::RgbaImage::new(SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = frame.at(x, y);
            buf.put_pixel(x, y, image::Rgba([p.r, p.g, p.b, p.a]));
        }
    }
    buf.save(&path).expect("write gpu_billboard_render.png");
    path
}

// ---------------------------------------------------------------------------
// The test
// ---------------------------------------------------------------------------

#[test]
fn gpu_particles_render_via_indirect_billboard_draw_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    // --- Compute: spawn live particles via the real production path ----------
    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // A few frames of spawning. Each spawns a handful at the origin (speed 0 ->
    // they stay put); they persist (long lifetime), so the compacted alive list +
    // indirect_args.instance_count grow via the exact kernels that ship.
    let spawns = [6u32, 5, 4];
    let mut elapsed = 0.0f32;
    for &n in &spawns {
        elapsed += DT;
        run_frame(gpu, &pipelines, &buffers, &spawn_params(n, elapsed));
    }
    let expected_alive: u32 = spawns.iter().sum();

    // Sanity-check the compute output the indirect draw will consume: the GPU
    // produced the alive count, and the live particles are white, size 1, at the
    // origin (so the draw is a clean centered white footprint).
    let instance_count = read_instance_count(gpu, &buffers);
    assert_eq!(
        instance_count, expected_alive,
        "indirect_args.instance_count must equal the spawned-and-persisted count \
         ({expected_alive}) produced by record_emitter_frame"
    );
    let live = read_live_particles(gpu, &buffers);
    assert_eq!(live.len(), expected_alive as usize, "live particle count");
    for p in &live {
        assert_eq!(p.position, [0.0, 0.0, 0.0], "speed 0 => particle at origin");
        assert_eq!(p.color, [1.0, 1.0, 1.0, 1.0], "spawn kernel inits white");
        assert!((p.size - 1.0).abs() < 1e-6, "spawn kernel inits size 1.0");
    }

    // --- Build the production draw pipeline (vertex-pull) --------------------
    // If Metal could not read storage buffers in the vertex stage, this call
    // would fail here; it succeeds, so the vertex-pull path is used (no fallback).
    let billboard = VfxGpuBillboardPipeline::new(gpu, COLOR_FORMAT, DEPTH_FORMAT, 1);
    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.view_bg"),
        layout: &billboard.view_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });
    let draw = DrawState {
        billboard,
        view_buffer,
        view_bind_group,
    };

    let camera = test_camera();
    let total = (SIZE * SIZE) as usize;
    let mid = SIZE as f32 / 2.0;

    // --- Frame 1: camera on +Z looking at the origin ------------------------
    // Eye distance 3.0: a size-1.0 quad at the origin covers a comfortable,
    // bounded fraction of the 60deg-FOV frame.
    let xf_front = camera_looking_at_origin(Vec3::new(0.0, 0.0, 3.0));
    let uniform_front = build_view_uniform(&camera, &xf_front, 0.0);
    let frame = render_gpu_billboards(gpu, &draw, &buffers, &uniform_front);

    // Write the artifact before asserting, so a failing run still leaves an image.
    let png_path = write_png(&frame);
    eprintln!("gpu billboard render artifact: {}", png_path.display());

    // (a) Center pixel is the particle color (white), opaque, not background.
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        Frame::is_white(center),
        "center pixel must be the particle color white (got {center:?})"
    );
    assert!(
        center.a > 200,
        "center pixel must be opaque (got {center:?})"
    );

    // (b) A corner pixel is still the cleared black background (centered quad).
    let corner = frame.at(2, 2);
    assert!(
        corner.r < 40 && corner.g < 40 && corner.b < 40,
        "corner pixel must remain background black (got {corner:?})"
    );

    // (c) The white footprint is substantial but NOT nearly full-screen: bounds
    //     the rendered billboard size (proves it is a centered billboard).
    let white = frame.white_pixel_count();
    let frac = white as f64 / total as f64;
    assert!(
        frac > 0.05,
        "white footprint too small: {white}/{total} = {frac:.3} (indirect draw rendered nothing?)"
    );
    assert!(
        frac < 0.90,
        "white footprint nearly full-screen: {white}/{total} = {frac:.3} (quad is not a centered billboard?)"
    );

    // (d) The footprint is centered around the framebuffer middle.
    let (cx, cy) = frame.white_centroid().expect("some white pixels");
    assert!(
        (cx - mid).abs() < 12.0 && (cy - mid).abs() < 12.0,
        "white footprint must be centered: centroid ({cx:.1}, {cy:.1}), want ~({mid}, {mid})"
    );

    // --- Frame 2: camera-facing check from an oblique angle -----------------
    // Move the camera off-axis but keep it aimed at the origin. A camera-facing
    // billboard still presents flat to the viewer, so the center stays covered
    // and the footprint stays centered. A world-aligned quad would foreshorten.
    let xf_angled = camera_looking_at_origin(Vec3::new(2.0, 0.0, 2.5));
    let uniform_angled = build_view_uniform(&camera, &xf_angled, 0.0);
    let frame2 = render_gpu_billboards(gpu, &draw, &buffers, &uniform_angled);

    let center2 = frame2.at(SIZE / 2, SIZE / 2);
    assert!(
        Frame::is_white(center2),
        "from a rotated camera the billboard center must still be white (got {center2:?})"
    );
    let white2 = frame2.white_pixel_count();
    let frac2 = white2 as f64 / total as f64;
    assert!(
        frac2 > 0.05,
        "camera-facing billboard footprint too small from angle: {white2}/{total} = {frac2:.3}"
    );
    let (cx2, cy2) = frame2
        .white_centroid()
        .expect("some white pixels from angle");
    assert!(
        (cx2 - mid).abs() < 16.0 && (cy2 - mid).abs() < 16.0,
        "camera-facing footprint must stay centered from angle: centroid ({cx2:.1}, {cy2:.1})"
    );

    eprintln!(
        "gpu_particles_render_via_indirect_billboard_draw_on_gpu: ran on {:?}; \
         instance_count={instance_count}; frame1 center={:?} white_frac={:.3} \
         centroid=({:.1},{:.1}); frame2 center={:?} white_frac={:.3} centroid=({:.1},{:.1})",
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

// ---------------------------------------------------------------------------
// Color-over-lifetime: the indirect draw renders the per-particle GPU color
// ---------------------------------------------------------------------------
//
// The spawn kernel authors the start color and the sim shader overwrites it from
// the baked color-over-lifetime gradient LUT keyed on `life_t = age / lifetime`.
// This test spawns particles at the origin, ages them (over several sim frames
// with spawn_count = 0 after the first) to a known `life_t`, then renders through
// the SAME production indirect-billboard draw and asserts the framebuffer shows
// the gradient color at that `life_t` — not the white the old hardcoded spawn /
// fake-color stand-in produced. An OPAQUE gradient is used so the straight-alpha
// composite over black reproduces the particle RGB directly (independent of how
// many identical-color billboards overlap).

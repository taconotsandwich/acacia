#[test]
fn gpu_device_new_returns_result_not_panic() {
    let result = GpuDevice::new(None);
    match result {
        Ok(device) => {
            assert!(!device.is_device_lost());
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("no adapter: GpuDevice::new correctly returned Err(NoAdapter)");
        }
        Err(other) => {
            eprintln!("GpuDevice::new returned non-NoAdapter error (still no panic): {other}");
        }
    }
}

// ---------------------------------------------------------------------------
// 7. Surface clear offscreen (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn surface_clear_offscreen() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();

    let tex_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "clear_target",
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    let tex_view = textures.view(tex_handle).unwrap();

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("clear_encoder"),
        });

    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: tex_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 1.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
    }

    gpu.submit(encoder.finish());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 8. Texture resize/recreate (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn texture_resize_recreate() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();

    let small_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "small_texture",
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    textures.destroy(small_handle).unwrap();
    assert!(
        textures.view(small_handle).is_err(),
        "stale handle must be invalid after destroy"
    );

    let large_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "large_texture",
            size: Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    assert!(
        textures.view(large_handle).is_ok(),
        "128x128 texture view must be accessible"
    );
    assert!(
        textures.texture(large_handle).is_ok(),
        "128x128 texture raw handle must be accessible"
    );

    let raw = textures.texture(large_handle).unwrap();
    assert_eq!(raw.width(), 128);
    assert_eq!(raw.height(), 128);
}

// ---------------------------------------------------------------------------
// 9. Adapter info snapshot (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn adapter_info_snapshot() {
    let Some(gpu) = try_init_gpu() else { return };

    let info = gpu.adapter_info();

    let backend_str = format!("{:?}", info.backend);
    let device_type_str = format!("{:?}", info.device_type);

    assert!(!backend_str.is_empty());
    assert!(!device_type_str.is_empty());
}

// ---------------------------------------------------------------------------
// 10. Offscreen render determinism (Batch 5)
// ---------------------------------------------------------------------------

#[test]
#[allow(unused_variables)]
fn offscreen_triangle_render_determinism() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut shaders = ShaderModuleStore::new();
    let bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    const BYTES_PER_PIXEL: u32 = 4;
    const READBACK_SIZE: u64 = (WIDTH * HEIGHT * BYTES_PER_PIXEL) as u64;

    let vs_source = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}
"#;

    let fs_source = r#"
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 1.0, 0.0, 1.0);
}
"#;

    let vs = shaders.create(gpu, "det_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "det_fs", fs_source).unwrap();

    let pipeline_handle = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "det_triangle",
                layout: &[],
                vertex: VertexState {
                    shader: vs,
                    entry_point: "vs_main",
                    buffers: &[],
                },
                fragment: Some(FragmentState {
                    shader: fs,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    macro_rules! render_pass {
        ($pass_label:expr, $readback_label:expr) => {{
            let tex_handle = textures.create(
                gpu,
                &TextureDescriptor {
                    label: "det_target",
                    size: Extent3d {
                        width: WIDTH,
                        height: HEIGHT,
                        depth_or_array_layers: 1,
                    },
                    format: TextureFormat::Rgba8Unorm,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                },
            );
            let readback_handle = buffers.create(
                gpu,
                &BufferDescriptor {
                    label: $readback_label,
                    size: READBACK_SIZE,
                    usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                },
            );

            let tex_view = textures.view(tex_handle).unwrap();
            let raw_texture = textures.texture(tex_handle).unwrap();
            let readback_wgpu = buffers.get(readback_handle).unwrap();

            let mut encoder =
                gpu.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some($pass_label),
                    });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some($pass_label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: tex_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    ..Default::default()
                });
                pass.set_pipeline(pipelines.get_render(pipeline_handle).unwrap());
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: raw_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: readback_wgpu,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(WIDTH * BYTES_PER_PIXEL),
                        rows_per_image: Some(HEIGHT),
                    },
                },
                Extent3d {
                    width: WIDTH,
                    height: HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
            gpu.submit(encoder.finish());

            let readback_wgpu = buffers.get(readback_handle).unwrap();
            let slice = readback_wgpu.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                tx.send(r).unwrap();
            });
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = slice.get_mapped_range();
            let out = mapped.to_vec();
            drop(mapped);
            textures.destroy(tex_handle).unwrap();
            out
        }};
    }

    let pixels_a = render_pass!("det_pass_a", "readback_a");
    let pixels_b = render_pass!("det_pass_b", "readback_b");

    assert_eq!(
        pixels_a.len(),
        pixels_b.len(),
        "pixel buffer sizes must match between renders"
    );
    assert_eq!(
        pixels_a, pixels_b,
        "identical renders must produce identical pixel output"
    );

    let green_pixel_count = pixels_a
        .chunks_exact(4)
        .filter(|rgba| rgba[0] == 0 && rgba[1] == 255 && rgba[2] == 0 && rgba[3] == 255)
        .count();

    assert_eq!(
        green_pixel_count,
        (WIDTH * HEIGHT) as usize,
        "full-screen triangle must cover all pixels with the expected color"
    );
}

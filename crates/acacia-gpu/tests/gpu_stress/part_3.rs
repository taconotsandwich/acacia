#[test]
fn stress_realtime_render_loop() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const WIDTH: u32 = 3840;
    const HEIGHT: u32 = 2160;
    const FRAME_COUNT: u32 = 14400; // 240fps * 60s

    let vs_source = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(pos[idx], 0.0, 1.0);
    out.uv = pos[idx] * 0.5 + 0.5;
    return out;
}
"#;

    let fs_source = r#"
struct FrameData {
    time: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> frame: FrameData;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = frame.time;
    let r = sin(in.uv.x * 6.28 + t) * 0.5 + 0.5;
    let g = sin(in.uv.y * 6.28 + t * 1.3) * 0.5 + 0.5;
    let b = sin((in.uv.x + in.uv.y) * 3.14 + t * 0.7) * 0.5 + 0.5;
    return vec4<f32>(r, g, b, 1.0);
}
"#;

    let vs = shaders.create(gpu, "rt_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "rt_fs", fs_source).unwrap();

    let uniform_layout = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("rt_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        },
    );

    let pipeline = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "rt_pipeline",
                layout: &[uniform_layout],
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
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    let uniform_buf = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "rt_uniform",
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        },
    );

    let bg = bind_groups
        .create_group(
            gpu,
            uniform_layout,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: uniform_buf,
            }],
            &buffers,
            &textures,
            &SamplerCache::new(),
        )
        .unwrap();

    let color_desc = TextureDescriptor {
        label: "rt_color",
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    let depth_desc = TextureDescriptor {
        label: "rt_depth",
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Depth32Float,
        usage: TextureUsages::RENDER_ATTACHMENT,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    let readback_buf = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "rt_readback",
            size: (WIDTH * HEIGHT * 4) as u64,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    for frame in 0..FRAME_COUNT {
        let time = frame as f32 * (1.0 / 60.0);

        let uniform_data: [f32; 4] = [time, 0.0, 0.0, 0.0];
        buffers
            .write(gpu, uniform_buf, 0, bytemuck::cast_slice(&uniform_data))
            .unwrap();

        let color_target = pool.acquire(&mut textures, gpu, &color_desc);
        let depth_target = pool.acquire(&mut textures, gpu, &depth_desc);

        let color_view = textures.view(color_target).unwrap();
        let depth_view = textures.view(depth_target).unwrap();

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rt_frame"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rt_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.02,
                            g: 0.02,
                            b: 0.05,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipelines.get_render(pipeline).unwrap());
            pass.set_bind_group(0, Some(bind_groups.get_group(bg).unwrap()), &[]);
            pass.draw(0..3, 0..1);
        }

        let do_readback = frame == 0 || frame == FRAME_COUNT / 2 || frame == FRAME_COUNT - 1;
        if do_readback {
            let raw = textures.texture(color_target).unwrap();
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: raw,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: buffers.get(readback_buf).unwrap(),
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(WIDTH * 4),
                        rows_per_image: Some(HEIGHT),
                    },
                },
                Extent3d {
                    width: WIDTH,
                    height: HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
        }

        gpu.submit(encoder.finish());

        if do_readback {
            let rb = buffers.get(readback_buf).unwrap();
            let slice = rb.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                tx.send(r).unwrap();
            });
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();

            let mapped = slice.get_mapped_range();
            let pixels: &[u8] = &mapped;

            let non_black = pixels
                .chunks_exact(4)
                .any(|rgba| rgba[0] != 0 || rgba[1] != 0 || rgba[2] != 0);
            assert!(
                non_black,
                "frame {frame}: render output must not be all black"
            );

            if frame > 0 {
                let unique_colors: std::collections::HashSet<[u8; 4]> = pixels
                    .chunks_exact(4)
                    .map(|c| [c[0], c[1], c[2], c[3]])
                    .collect();
                assert!(
                    unique_colors.len() > 1,
                    "frame {frame}: animated shader must produce color variation"
                );
            }

            drop(mapped);
            rb.unmap();
        }

        pool.release(color_target);
        pool.release(depth_target);

        if frame % 60 == 59 {
            pool.evict_stale(&mut textures, 30);
        }
    }

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 14. Sustained compute + render interleave -- simulates game frame with
//     physics compute pass followed by rendering pass, repeated over time
// ---------------------------------------------------------------------------

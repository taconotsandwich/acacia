use super::*;
fn try_init_gpu() -> Option<&'static GpuDevice> {
    use std::mem::ManuallyDrop;
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<ManuallyDrop<GpuDevice>>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => Some(ManuallyDrop::new(device)),
        Err(_) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
    .map(|d| &**d)
}

#[test]
fn minimal_clear_pass_executes() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output_handle);
    graph.add_pass("clear", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn compute_pass_executes() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.add_compute_pass("compute", |b| {
        b.write_buffer("data", wgpu::BufferUsages::STORAGE, 256);
        b.set_compute_execute(|_ctx, _res| {});
    });
    graph.add_pass("render", |b| {
        b.read_buffer("data");
        b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("final", |b| {
        b.read("color");
        b.write_to("output");
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn msaa_color_pass_resolves_for_later_single_sample_pass() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba8Unorm);
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
        b.set_execute(|_ctx, _res| {});
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(result.is_ok());
}

#[test]
fn two_pass_chain_executes_in_order() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    let sequence = Arc::new(AtomicU32::new(0));

    let mut graph = RenderGraph::new(64, 64);

    let s1 = sequence.clone();
    graph.add_pass("first", |b| {
        b.write_color("intermediate", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            assert_eq!(
                s1.fetch_add(1, Ordering::SeqCst),
                0,
                "first pass ran out of order"
            );
        });
    });

    let s2 = sequence.clone();
    graph.import_texture("output", output_handle);
    graph.add_pass("second", |b| {
        b.read("intermediate");
        b.write_to("output");
        b.set_execute(move |_ctx, _res| {
            assert_eq!(
                s2.fetch_add(1, Ordering::SeqCst),
                1,
                "second pass ran out of order"
            );
        });
    });
    graph.set_output("output");

    graph
        .execute(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();
    assert_eq!(sequence.load(Ordering::SeqCst), 2);
}

#[test]
fn overdraw_uses_load_not_clear() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let width = 64u32;
    let height = 64u32;
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(width, height);
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(|_ctx, _res| {});
    });
    graph.add_pass("gizmos", |b| {
        b.write_color("ldr", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(|_ctx, _res| {});
    });
    graph.import_texture("output", output_handle);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });
    graph.set_output("output");

    let gizmos_pass = &graph.passes[1];
    let ldr_id = graph.resource_names["ldr"];
    assert!(
        gizmos_pass.reads.contains(&ldr_id),
        "gizmos should have implicit read on ldr"
    );
    assert!(
        gizmos_pass.color_outputs.contains(&ldr_id),
        "gizmos should write to ldr"
    );

    graph
        .execute(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(output_handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = slice.get_mapped_range();
    for (i, chunk) in data.chunks(4).enumerate() {
        assert_eq!(
            chunk,
            &[0, 0, 0, 255],
            "pixel {i}: expected black, got {:?}",
            chunk
        );
    }
}

#[test]
fn orphan_pass_callback_never_invoked() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let dead_called = Arc::new(AtomicBool::new(false));

    let mut graph = RenderGraph::new(64, 64);

    graph.import_texture("output", output_handle);
    graph.add_pass("live", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {});
    });

    let dc = dead_called.clone();
    graph.add_pass("dead", |b| {
        b.write_color("nobody_reads_this", wgpu::TextureFormat::Rgba8Unorm);
        b.set_execute(move |_ctx, _res| {
            dc.store(true, Ordering::SeqCst);
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(matches!(
        result,
        Err(RenderGraphError::OrphanWriter { ref pass, ref resource })
            if pass == "dead" && resource == "nobody_reads_this"
    ));
    assert!(!dead_called.load(Ordering::SeqCst));
}

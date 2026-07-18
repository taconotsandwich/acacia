use super::*;

/// Render the terrain GBuffer albedo to an offscreen `Rgba8UnormSrgb`
/// target and return the tightly-packed pixels.
pub(super) fn render_gbuffer_albedo(world: &World, width: u32, height: u32) -> Vec<u8> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let albedo = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::ALBEDO,
        "terrain_golden_albedo",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    TerrainGBufferFeature.build(&mut graph, world);
    graph.set_output(resources::ALBEDO);
    execute(&mut graph, &mut textures, world);
    read_rgba8(gpu, &textures, albedo, width, height)
}

/// A solid-color RGBA8 splatmap chunk assigning full weight to layer 0
/// (channel R = 255) for every texel.
pub(super) fn layer0_splatmap(resolution: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&[255, 0, 0, 0]);
    }
    v
}

/// Read back an `Rgba16Float` attachment, decoding each f16 channel to
/// `f32` (4 per pixel, tightly packed). Used for the NORMAL GBuffer
/// attachment, whose values encode `world_normal * 0.5 + 0.5`.
fn read_rgba16f(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded = width * 8; // 4 channels * 2 bytes (f16)
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.golden.rgba16f_readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).expect("readback texture exists");
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.golden.rgba16f_readback.encoder"),
        });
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
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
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
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let mut out = vec![0f32; (width * height * 4) as usize];
    for row in 0..height as usize {
        let src = row * padded as usize;
        for col in 0..(width * 4) as usize {
            let o = src + col * 2;
            out[row * (width * 4) as usize + col] =
                half::f16::from_le_bytes([mapped[o], mapped[o + 1]]).to_f32();
        }
    }
    drop(mapped);
    staging.unmap();
    out
}

/// Read back a `Depth32Float` attachment as `f32` depths (one per pixel,
/// tightly packed). Mirrors `acacia-material`'s `read_depth32_texture`.
fn read_depth32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.golden.depth_readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).expect("readback texture exists");
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.golden.depth_readback.encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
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
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let mut out = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src = row * padded as usize;
        for col in 0..width as usize {
            let o = src + col * 4;
            out[row * width as usize + col] =
                f32::from_le_bytes([mapped[o], mapped[o + 1], mapped[o + 2], mapped[o + 3]]);
        }
    }
    drop(mapped);
    staging.unmap();
    out
}

/// Convert `[0, 1]`-ranged RGBA float channels (4 per pixel) to viewable
/// RGBA8 for a golden PNG. Out-of-range values clamp.
pub(super) fn floats_to_rgba8(floats: &[f32]) -> Vec<u8> {
    floats
        .iter()
        .map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

/// Convert a depth buffer to a grayscale RGBA8 image, normalized over the
/// observed `[min, max]` so the terrain silhouette is visible regardless
/// of the absolute depth range.
pub(super) fn depth_to_rgba8(depths: &[f32]) -> Vec<u8> {
    let finite: Vec<f32> = depths.iter().copied().filter(|d| d.is_finite()).collect();
    let min = finite.iter().copied().fold(f32::INFINITY, f32::min);
    let max = finite.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let span = (max - min).max(1e-6);
    let mut out = Vec::with_capacity(depths.len() * 4);
    for &d in depths {
        let g = (((d - min) / span) * 255.0).round().clamp(0.0, 255.0) as u8;
        out.extend_from_slice(&[g, g, g, 255]);
    }
    out
}

/// Create an offscreen attachment texture and import it under `name`.
/// `size` is `(width, height)` in pixels — bundled into a tuple so this
/// plumbing helper stays under clippy's argument-count threshold.
fn import_attachment(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    graph: &mut RenderGraph,
    name: &str,
    label: &'static str,
    format: TextureFormat,
    size: (u32, u32),
) -> TextureHandle {
    let (width, height) = size;
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    graph.import_texture(name, handle);
    handle
}

/// Run the GBuffer pass, reading back the NORMAL attachment as decoded
/// floats. The ALBEDO attachment is imported too (it is the graph output)
/// so the pass's color targets are all backed by real textures.
pub(super) fn render_gbuffer_normal(world: &World, width: u32, height: u32) -> Vec<f32> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let _albedo = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::ALBEDO,
        "terrain_golden_albedo",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    let normal = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::NORMAL,
        "terrain_golden_normal",
        TextureFormat::Rgba16Float,
        (width, height),
    );
    TerrainGBufferFeature.build(&mut graph, world);
    graph.set_output(resources::ALBEDO);
    execute(&mut graph, &mut textures, world);
    read_rgba16f(gpu, &textures, normal, width, height)
}

/// Run the dedicated debug-LOD replacement pass, reading back the OUTPUT
/// color attachment.
pub(super) fn render_debug_lod(world: &World, width: u32, height: u32) -> Vec<u8> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let output = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::OUTPUT,
        "terrain_golden_output",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    TerrainDebugLodFeature.build(&mut graph, world);
    graph.set_output(resources::OUTPUT);
    execute(&mut graph, &mut textures, world);
    read_rgba8(gpu, &textures, output, width, height)
}

/// Run the terrain shadow pass into an imported shadow atlas, reading the
/// depth back.
pub(super) fn render_shadow_depth(world: &World, width: u32, height: u32) -> Vec<f32> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let atlas = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::SHADOW_ATLAS,
        "terrain_golden_shadow_atlas",
        TextureFormat::Depth32Float,
        (width, height),
    );
    // The terrain shadow feature attaches to the atlas as an *additional*
    // writer (`write_to`) — it expects the mesh shadow pass to have
    // already declared the atlas as a depth target. Stand in for that with
    // a stub depth-declaring pass (clears to 1.0); terrain then draws its
    // depth on top. Mirrors `shadow_feature_attaches_when_atlas_present_*`.
    graph.add_pass("stub_atlas_declarer", |b| {
        b.write_depth_region(
            resources::SHADOW_ATLAS,
            TextureFormat::Depth32Float,
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        b.set_execute(|_, _| {});
    });
    TerrainShadowFeature.build(&mut graph, world);
    graph.set_output(resources::SHADOW_ATLAS);
    execute(&mut graph, &mut textures, world);
    read_depth32(gpu, &textures, atlas, width, height)
}

/// Execute a built graph against the world's GpuDevice with fresh
/// per-call GPU stores.
fn execute(graph: &mut RenderGraph, textures: &mut TextureStore, world: &World) {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        )
        .unwrap();
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

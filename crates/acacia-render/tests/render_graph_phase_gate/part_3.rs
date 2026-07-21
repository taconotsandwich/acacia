/// Render-graph multiview foundation: a single multiview pass writes distinct
/// depth values to two array layers, keyed by `@builtin(view_index)`, and the
/// readback proves `view_index -> layer` routing.
///
/// This exercises the whole foundation slice end-to-end:
/// - `write_depth_array(.., layer_count = 2)` allocates a `D2` depth texture
///   with `depth_or_array_layers = 2` (default view = `D2Array`),
/// - `set_multiview(2)` makes `execute.rs` set `multiview_mask = 0b11`,
/// - a pipeline built with the *same* mask draws once; the GPU broadcasts the
///   draw across both layers with `view_index` selecting the layer,
/// - the vertex shader writes depth `z = 0.25` for layer 0 and `z = 0.75` for
///   layer 1, so the two layers must differ after a single pass.
///
/// Gated on `Features::MULTIVIEW`; on this Metal machine it runs for real.
#[test]
fn gpu_multiview_depth_array_routes_by_view_index() {
    use std::num::NonZeroU32;
    use std::sync::{Arc, Mutex};

    let Some(gpu) = try_init_gpu() else { return };
    if !gpu.supports_multiview() {
        eprintln!("skipping multiview test: device lacks Features::MULTIVIEW");
        return;
    }

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    const RES: u32 = 64;
    const LAYERS: u32 = 2;
    const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    // Plain MULTIVIEW (no SELECTIVE_MULTIVIEW) requires the full contiguous
    // mask `(1 << LAYERS) - 1`; the pass and pipeline masks must match exactly.
    let multiview_mask = NonZeroU32::new((1u32 << LAYERS) - 1);

    // A depth-only multiview pipeline. The vertex shader covers the viewport
    // with one oversized triangle and derives its clip-space depth from
    // `@builtin(view_index)`, so each array layer receives a distinct depth.
    // No fragment shader / color target is needed for a depth-only pass.
    let shader = gpu
        .device()
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("multiview_depth"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(view_index) view: u32,
) -> VsOut {
    // Oversized triangle covering the whole viewport in clip space.
    var xy = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    // Layer 0 -> z = 0.25, layer 1 -> z = 0.75. Distinct per view_index.
    let z = 0.25 + 0.5 * f32(view);
    var out: VsOut;
    out.pos = vec4<f32>(xy[vid], z, 1.0);
    return out;
}
"#
                .into(),
            ),
        });

    let layout = gpu
        .device()
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("multiview_depth_layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });

    let pipeline = gpu
        .device()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("multiview_depth_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                // Always overwrite so the result is purely f(view_index),
                // independent of the cleared depth.
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            // Must match the render pass mask exactly (checked by wgpu-core).
            multiview_mask,
            cache: None,
        });

    // The graph allocates the depth array internally and returns it to the pool
    // after `execute`. `pool.release` does not destroy the texture, so its
    // handle (captured inside the pass callback) remains valid for readback.
    let captured: Arc<Mutex<Option<TextureHandle>>> = Arc::new(Mutex::new(None));

    let mut graph = RenderGraph::new(RES, RES);
    let cap = captured.clone();
    graph.add_pass("shadow_layers", move |b| {
        b.write_depth_array("shadow_array", DEPTH_FORMAT, RES, LAYERS);
        b.set_multiview(LAYERS);
        b.set_execute(move |ctx, res| {
            // Stash the physical handle for post-execute readback.
            let res_id = res.resource_names["shadow_array"];
            *cap.lock().unwrap() = res.allocations.texture_handle(res_id);

            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline);
            // One draw, broadcast across both layers by multiview.
            pass.draw(0..3, 0..1);
        });
    });
    graph.set_output("shadow_array");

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
        .expect("multiview graph execution failed");

    let depth_handle = captured
        .lock()
        .unwrap()
        .expect("depth array handle was not captured");

    // Read each layer's depth back via its own staging buffer. For
    // Depth32Float, bytes_per_row = RES * 4 = 256, already 256-aligned.
    let bytes_per_row = RES * 4;
    let total_bytes = (bytes_per_row * RES) as u64;

    let read_layer = |layer: u32| -> Vec<f32> {
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("multiview_depth_readback"),
            size: total_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = textures.texture(depth_handle).unwrap();
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                // `origin.z` selects the array layer to copy.
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::DepthOnly,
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
                width: RES,
                height: RES,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range();
        bytemuck::cast_slice::<u8, f32>(&data).to_vec()
    };

    let layer0 = read_layer(0);
    let layer1 = read_layer(1);

    // Every texel in a layer holds that layer's view_index-derived depth.
    let l0 = layer0[0];
    let l1 = layer1[0];
    assert!(
        (l0 - 0.25).abs() < 1e-4,
        "layer 0 depth should be 0.25 (view_index 0), got {l0}"
    );
    assert!(
        (l1 - 0.75).abs() < 1e-4,
        "layer 1 depth should be 0.75 (view_index 1), got {l1}"
    );
    assert!(
        (l0 - l1).abs() > 0.1,
        "layers must differ, proving view_index -> layer routing: l0={l0}, l1={l1}"
    );
    // Uniform within each layer (the full-screen triangle covered everything).
    assert!(
        layer0.iter().all(|&v| (v - l0).abs() < 1e-4),
        "layer 0 should be uniform"
    );
    assert!(
        layer1.iter().all(|&v| (v - l1).abs() < 1e-4),
        "layer 1 should be uniform"
    );
}

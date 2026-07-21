/// Base-layer multiview windows: two separate multiview passes write disjoint
/// contiguous layer windows of ONE depth array, proving `base_layer` routing.
///
/// A single 4-layer depth array is targeted by:
/// - pass A over window `[0, 2)` (2 views) writing depths {0.10, 0.30},
/// - pass B over window `[2, 4)` (2 views) writing depths {0.50, 0.70}.
///
/// Each pass binds an explicit `D2Array` view restricted to its window (base
/// layer + 2 layers) and a `multiview_mask` of `0b11`; `@builtin(view_index)`
/// is 0-based within the pass, so the physical layer is `base_layer +
/// view_index`. Reading all four layers back proves each holds exactly the
/// value its pass+view_index should have written.
///
/// This is discriminating against ignoring `base_layer`: pass B's values
/// (0.50/0.70) are distinct from pass A's (0.10/0.30), so if pass B clobbered
/// layers 0-1 instead of 2-3 the layer-0/1 assertions would fail. Two passes
/// of 2 views each also keep `view_count` well under the adapter cap (>= 2),
/// which a single 4-view pass might not on adapters capped below 4.
#[test]
fn gpu_multiview_base_layer_windows_route_disjoint_layers() {
    use std::num::NonZeroU32;
    use std::sync::{Arc, Mutex};

    let Some(gpu) = try_init_gpu() else { return };
    if !gpu.supports_multiview() {
        eprintln!("skipping multiview window test: device lacks Features::MULTIVIEW");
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
    const TOTAL_LAYERS: u32 = 4;
    const VIEWS: u32 = 2;
    const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    // Each window is VIEWS wide, so both passes (and their pipelines) use the
    // full contiguous mask `(1 << VIEWS) - 1`.
    let multiview_mask = NonZeroU32::new((1u32 << VIEWS) - 1);

    // Each pass writes `base_depth + 0.2 * view_index` so all four target layers
    // hold distinct values: pass A {0.10, 0.30}, pass B {0.50, 0.70}.
    let make_pipeline = |base_depth: f32, label: &str| -> wgpu::RenderPipeline {
        let src = format!(
            r#"
struct VsOut {{ @builtin(position) pos: vec4<f32> }};
@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(view_index) view: u32,
) -> VsOut {{
    var xy = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let z = {base_depth} + 0.2 * f32(view);
    var out: VsOut;
    out.pos = vec4<f32>(xy[vid], z, 1.0);
    return out;
}}
"#
        );
        let shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
        let layout = gpu
            .device()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: None,
                multiview_mask,
                cache: None,
            })
    };

    let pipeline_a = make_pipeline(0.10, "mv_window_a");
    let pipeline_b = make_pipeline(0.50, "mv_window_b");

    // The graph allocates the depth array internally and returns it to the pool
    // after `execute`; `pool.release` does not destroy it, so the handle stays
    // valid for readback.
    let captured: Arc<Mutex<Option<TextureHandle>>> = Arc::new(Mutex::new(None));

    let mut graph = RenderGraph::new(RES, RES);

    // Pass A: window [0, 2). Creates the shared 4-layer array.
    let cap = captured.clone();
    graph.add_pass("shadow_window_a", move |b| {
        b.write_depth_array_window("shadow_array", DEPTH_FORMAT, RES, TOTAL_LAYERS, 0, VIEWS);
        b.set_execute(move |ctx, res| {
            let res_id = res.resource_names["shadow_array"];
            *cap.lock().unwrap() = res.allocations.texture_handle(res_id);
            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline_a);
            pass.draw(0..3, 0..1);
        });
    });

    // Pass B: window [2, 4) of the SAME array. Reuses the existing resource.
    graph.add_pass("shadow_window_b", move |b| {
        b.write_depth_array_window(
            "shadow_array",
            DEPTH_FORMAT,
            RES,
            TOTAL_LAYERS,
            VIEWS,
            VIEWS,
        );
        b.set_execute(move |ctx, _res| {
            let pass = ctx.wgpu_pass();
            pass.set_pipeline(&pipeline_b);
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
        .expect("windowed multiview graph execution failed");

    let depth_handle = captured
        .lock()
        .unwrap()
        .expect("depth array handle was not captured");

    // Depth32Float: bytes_per_row = RES * 4 = 256, already 256-aligned.
    let bytes_per_row = RES * 4;
    let total_bytes = (bytes_per_row * RES) as u64;

    let read_layer = |layer: u32| -> Vec<f32> {
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("mv_window_readback"),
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

    // Expected per-layer depth: layer = base_layer + view_index.
    // Pass A base 0.10: layer0 = 0.10 (view 0), layer1 = 0.30 (view 1).
    // Pass B base 0.50: layer2 = 0.50 (view 0), layer3 = 0.70 (view 1).
    let expected = [0.10_f32, 0.30, 0.50, 0.70];
    for layer in 0..TOTAL_LAYERS {
        let data = read_layer(layer);
        let v = data[0];
        let want = expected[layer as usize];
        assert!(
            (v - want).abs() < 1e-4,
            "layer {layer} should hold {want} (base+view routing), got {v}"
        );
        // Uniform within the layer (full-screen triangle covered everything).
        assert!(
            data.iter().all(|&p| (p - v).abs() < 1e-4),
            "layer {layer} should be uniform, found a differing texel"
        );
    }
}

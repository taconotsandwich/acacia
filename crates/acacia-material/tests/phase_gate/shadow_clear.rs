use super::*;

#[test]
fn gpu_shadow_csm_clears_atlas_depth_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas_readback",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let world = World::new();
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    acacia_material::ShadowFeature.build(&mut graph, &world);
    graph.set_output("shadow_atlas");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("shadow atlas graph should execute");

    let depths = read_depth32_texture(gpu, &textures, shadow_atlas, width, height);
    let center = depths[((height / 2) * width + width / 2) as usize];
    assert!(
        (center - 1.0).abs() < 0.0001,
        "expected cleared shadow atlas depth to be 1.0, got {center}"
    );
}

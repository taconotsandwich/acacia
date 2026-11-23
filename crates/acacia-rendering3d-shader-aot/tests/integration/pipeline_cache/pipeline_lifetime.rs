use crate::render3d_bindings::render3d::fixture::Fixture;
use acacia_gpu::pipeline_cache::{CachedFragmentState, CachedRenderPipelineDesc, CachedVertexState};
use acacia_gpu::{GpuDevice, PipelineCache, ShaderModuleStore, api};
use acacia_gpu_test_support::{gpu_or_skip, gpu_test_graphics_config};

#[test]
fn equivalent_layouts_have_independent_ownership() {
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let desc = acacia_rhi::BindGroupLayoutDescriptor::new(vec![]);
    let first = gpu.create_bind_group_layout(&desc).unwrap();
    let clone = first.clone();
    let second = gpu.create_bind_group_layout(&desc).unwrap();
    first.destroy();
    for layout in [&first, &clone] {
        assert!(
            gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
                bind_group_layouts: &[Some(layout)],
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            gpu.create_bind_group(&api::BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: None,
                layout,
                entries: &[]
            })
            .is_err()
        );
    }
    gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
        bind_group_layouts: &[Some(&second)],
        ..Default::default()
    })
    .unwrap();
    gpu.create_bind_group(&api::BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: None,
        layout: &second,
        entries: &[],
    })
    .unwrap();
}

#[test]
fn invalidation_retires_handles_without_destroying_shared_pipelines() {
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let mut fixture = Fixture::new(&gpu);
    let mut shaders = ShaderModuleStore::new();
    let package = fixture
        .shaders
        .package(&acacia_shader::VariantKey::new("pbr_gbuffer", Default::default()))
        .unwrap();
    let shader_before = gpu.pipeline_cache().statistics();
    let first_shader = shaders.create(&gpu, "first", package).unwrap();
    let second_shader = shaders.create(&gpu, "second", package).unwrap();
    let shader_after = gpu.pipeline_cache().statistics();
    assert_eq!(shader_after.shader_builds, shader_before.shader_builds);
    assert_eq!(shader_after.shader_hits, shader_before.shader_hits + 2);
    let layout_desc = acacia_rhi::BindGroupLayoutDescriptor::new(vec![]);
    let first_layout = fixture.groups.create_layout(&gpu, &layout_desc);
    let second_layout = fixture.groups.create_layout(&gpu, &layout_desc);
    let pbr = &fixture.init.pbr_pipeline;
    let vertex = [acacia_mesh::SurfaceVertex::layout()];
    let targets: Vec<_> = [
        acacia_rhi::TextureFormat::Rgba16Uint,
        acacia_rhi::TextureFormat::Rgba16Uint,
        acacia_rhi::TextureFormat::Rg16Uint,
        acacia_rhi::TextureFormat::Rgba16Float,
        acacia_rhi::TextureFormat::Rgba8Uint,
    ]
    .into_iter()
    .map(|format| {
        Some(acacia_rhi::ColorTargetState {
            format,
            blend: None,
            write_mask: acacia_rhi::ColorWrites::ALL,
        })
    })
    .collect();
    let create = |cache: &mut PipelineCache, shader, scene| {
        cache
            .get_or_create_render(
                &gpu,
                &shaders,
                &fixture.groups,
                &CachedRenderPipelineDesc {
                    label: "lifetime",
                    layout: &[pbr.camera_bg_layout, scene, pbr.model_bg_layout, pbr.material_bg_layout],
                    vertex: CachedVertexState {
                        shader,
                        entry_point: "vs_main",
                        buffers: &vertex,
                    },
                    fragment: Some(CachedFragmentState {
                        shader,
                        entry_point: "fs_main",
                        targets: &targets,
                    }),
                    primitive: acacia_rhi::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: acacia_rhi::MultisampleState::default(),
                },
            )
            .unwrap()
    };
    let mut cache = PipelineCache::new();
    let mut clone = cache.clone();
    let mut independent = gpu.pipeline_cache();
    let before = gpu.pipeline_cache().statistics().render_builds;
    let first = create(&mut cache, first_shader, first_layout);
    let second = create(&mut clone, second_shader, second_layout);
    let separate = create(&mut independent, first_shader, first_layout);
    assert_ne!(first, second);
    let pipeline = cache.get_render(first).unwrap();
    assert_eq!(cache.get_render(second).unwrap(), pipeline);
    assert_eq!(independent.get_render(separate).unwrap(), pipeline);
    pipeline.destroy();
    assert!(clone.get_render(first).is_err());
    assert!(cache.get_render(second).is_ok());
    assert!(independent.get_render(separate).is_ok());
    clone.invalidate_shader(&[first_shader], &shaders);
    assert!(cache.get_render(first).is_err());
    assert_eq!(cache.get_render(second).unwrap(), pipeline);
    assert_eq!(independent.get_render(separate).unwrap(), pipeline);
    let replacement = create(&mut cache, first_shader, first_layout);
    assert_ne!(replacement, first);
    let rebuilt = cache.get_render(replacement).unwrap();
    assert_ne!(rebuilt, pipeline);
    cache.invalidate_layout(&[first_layout]);
    assert!(clone.get_render(replacement).is_err());
    assert!(clone.get_render(first).is_err());
    let final_handle = create(&mut clone, first_shader, first_layout);
    assert_ne!(final_handle, replacement);
    assert!(cache.get_render(first).is_err());
    assert_eq!(cache.get_render(final_handle).unwrap(), rebuilt);
    assert_eq!(gpu.pipeline_cache().statistics().render_builds, before + 2);
    shaders.get(first_shader).unwrap().destroy();
    let unaffected = create(&mut independent, second_shader, second_layout);
    assert_eq!(
        independent.get_render(unaffected).unwrap(),
        rebuilt,
        "destroying one shader owner must not invalidate another owner's request"
    );
}

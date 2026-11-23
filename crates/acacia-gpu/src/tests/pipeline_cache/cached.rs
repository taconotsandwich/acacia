use super::{CachedComputePipelineDesc, CachedRenderPipelineDesc, CachedVertexState, PipelineCache};
use crate::api::{ShaderArtifactPackage, ShaderEntryPoint};
use crate::handle::{GpuBindGroupLayoutId, GpuShaderModuleId};
use crate::test_helpers::backend::Fixture;
use crate::{BindGroupStore, GpuDevice, ShaderModuleStore};
use acacia_rhi::{
    ArtifactFormatId, BindGroupLayoutDescriptor, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage,
};
use std::sync::Arc;

/// A device, the stores a cache reads, two shaders of `stage` and two layouts.
struct Objects {
    _fixture: Fixture,
    gpu: GpuDevice,
    shaders: ShaderModuleStore,
    bind_groups: BindGroupStore,
    shader: [GpuShaderModuleId; 2],
    layout: [GpuBindGroupLayoutId; 2],
}

impl Objects {
    fn new(stage: ShaderStage) -> Self {
        let fixture = Fixture::with_resources();
        let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
        let mut shaders = ShaderModuleStore::new();
        let shader = [1, 2].map(|seed| {
            shaders
                .create(&gpu, "cached pipeline shader", &package(&gpu, stage, seed))
                .unwrap()
        });
        let mut bind_groups = BindGroupStore::new();
        let layout = [(); 2].map(|()| bind_groups.create_layout(&gpu, &BindGroupLayoutDescriptor::new(vec![])));
        Self {
            _fixture: fixture,
            gpu,
            shaders,
            bind_groups,
            shader,
            layout,
        }
    }

    fn render(&self, cache: &mut PipelineCache) -> crate::GpuRenderPipelineId {
        let layout = [self.layout[0]];
        let desc = CachedRenderPipelineDesc {
            label: "cached render pipeline",
            layout: &layout,
            vertex: CachedVertexState {
                shader: self.shader[0],
                entry_point: "main",
                buffers: &[],
            },
            fragment: None,
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
        };
        cache
            .get_or_create_render(&self.gpu, &self.shaders, &self.bind_groups, &desc)
            .unwrap()
    }

    fn compute(&self, cache: &mut PipelineCache) -> crate::GpuComputePipelineId {
        let layout = [self.layout[0]];
        let desc = CachedComputePipelineDesc {
            label: "cached compute pipeline",
            layout: &layout,
            shader: self.shader[0],
            entry_point: "main",
        };
        cache
            .get_or_create_compute(&self.gpu, &self.shaders, &self.bind_groups, &desc)
            .unwrap()
    }
}

/// A package for `gpu`'s backend with one `main` entry point of `stage`,
/// told apart from other packages by `seed`.
fn package(gpu: &GpuDevice, stage: ShaderStage, seed: u8) -> ShaderArtifactPackage {
    ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [seed; 32],
            artifact_digest: [seed; 32],
            interface_digest: [seed; 32],
            artifact: ShaderArtifact {
                backend: gpu.backend().id,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: Arc::from([]),
                backend_abi: Arc::from([]),
            },
        }],
        vec![ShaderEntryPoint {
            stage,
            name: "main".to_string(),
            id: ShaderEntryPointId::new(1, u64::from(seed)).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap()
}

#[test]
fn a_render_pipeline_keeps_its_handle_until_it_is_destroyed() {
    let objects = Objects::new(ShaderStage::Vertex);
    let mut cache = PipelineCache::new();
    let first = objects.render(&mut cache);
    assert_eq!(objects.render(&mut cache), first);

    cache.get_render(first).unwrap().destroy();
    let second = objects.render(&mut cache);
    assert_ne!(second, first, "a destroyed pipeline is made again");
    assert!(cache.get_render(first).is_err());
    assert!(cache.get_render(second).is_ok());
}

#[test]
fn a_compute_pipeline_keeps_its_handle_until_it_is_destroyed() {
    let objects = Objects::new(ShaderStage::Compute);
    let mut cache = PipelineCache::new();
    let first = objects.compute(&mut cache);
    assert_eq!(objects.compute(&mut cache), first);

    cache.get_compute(first).unwrap().destroy();
    let second = objects.compute(&mut cache);
    assert_ne!(second, first, "a destroyed pipeline is made again");
    assert!(cache.get_compute(first).is_err());
    assert!(cache.get_compute(second).is_ok());
}

#[test]
fn invalidating_a_shader_or_layout_drops_only_the_pipelines_using_it() {
    let objects = Objects::new(ShaderStage::Vertex);
    let mut cache = PipelineCache::new();
    let pipeline = objects.render(&mut cache);
    cache.invalidate_shader(&[objects.shader[1]], &objects.shaders);
    cache.invalidate_layout(&[objects.layout[1]]);
    assert!(cache.get_render(pipeline).is_ok());

    cache.invalidate_shader(&[objects.shader[0]], &objects.shaders);
    assert!(cache.get_render(pipeline).is_err());
    let pipeline = objects.render(&mut cache);
    cache.invalidate_layout(&[objects.layout[0]]);
    assert!(cache.get_render(pipeline).is_err());
}

#[test]
fn invalidating_a_shader_or_layout_drops_the_compute_pipelines_using_it() {
    let objects = Objects::new(ShaderStage::Compute);
    let mut cache = PipelineCache::new();
    let pipeline = objects.compute(&mut cache);
    cache.invalidate_shader(&[objects.shader[1]], &objects.shaders);
    cache.invalidate_layout(&[objects.layout[1]]);
    assert!(cache.get_compute(pipeline).is_ok());

    cache.invalidate_shader(&[objects.shader[0]], &objects.shaders);
    assert!(cache.get_compute(pipeline).is_err());
    let pipeline = objects.compute(&mut cache);
    cache.invalidate_layout(&[objects.layout[0]]);
    assert!(cache.get_compute(pipeline).is_err());
}

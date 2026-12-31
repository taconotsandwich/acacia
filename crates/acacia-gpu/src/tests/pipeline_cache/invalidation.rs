use super::CompilerBlock;
use crate::pipeline_cache::{
    CachedComputePipelineDesc, CachedFragmentState, CachedRenderPipelineDesc, CachedVertexState,
};
use crate::test_helpers::backend::Fixture;
use crate::{
    BindGroupStore, GpuDevice, GpuError, GpuShaderModuleId, PipelineCache, ShaderArtifactPackage, ShaderEntryPoint,
    ShaderModuleStore,
};
use acacia_rhi::{ArtifactFormatId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};
use std::sync::{Arc, mpsc};

fn package(fixture: &Fixture, version: u8) -> ShaderArtifactPackage {
    ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [version; 32],
            artifact_digest: [version; 32],
            interface_digest: [1; 32],
            artifact: ShaderArtifact {
                backend: fixture.gpu.backend().id,
                format: ArtifactFormatId::SPIR_V,
                payload: [].into(),
                backend_abi: [].into(),
            },
        }],
        [ShaderStage::Vertex, ShaderStage::Fragment, ShaderStage::Compute]
            .into_iter()
            .enumerate()
            .map(|(index, stage)| ShaderEntryPoint {
                stage,
                name: "main".into(),
                id: ShaderEntryPointId::new(u64::from(version), index as u64 + 1).unwrap(),
            })
            .collect(),
        Vec::new(),
    )
    .unwrap()
}

fn render(
    cache: &mut PipelineCache,
    gpu: &GpuDevice,
    modules: &ShaderModuleStore,
    groups: &BindGroupStore,
    module: GpuShaderModuleId,
) -> Result<crate::GpuRenderPipelineId, GpuError> {
    cache.get_or_create_render(
        gpu,
        modules,
        groups,
        &CachedRenderPipelineDesc {
            label: "invalidation",
            layout: &[],
            vertex: CachedVertexState {
                shader: module,
                entry_point: "main",
                buffers: &[],
            },
            fragment: Some(CachedFragmentState {
                shader: module,
                entry_point: "main",
                targets: &[],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
        },
    )
}

fn compute(
    cache: &mut PipelineCache,
    gpu: &GpuDevice,
    modules: &ShaderModuleStore,
    groups: &BindGroupStore,
    module: GpuShaderModuleId,
) -> Result<crate::GpuComputePipelineId, GpuError> {
    cache.get_or_create_compute(
        gpu,
        modules,
        groups,
        &CachedComputePipelineDesc {
            label: "invalidation",
            layout: &[],
            shader: module,
            entry_point: "main",
        },
    )
}

#[test]
fn invalidation_evicts_pending_and_completed_compilations_without_touching_other_shaders() {
    for pending in [false, true] {
        let fixture = Fixture::with_resources();
        let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
        let mut modules = ShaderModuleStore::new();
        let groups = BindGroupStore::new();
        let affected = modules.create(&gpu, "affected", &package(&fixture, 1)).unwrap();
        let unrelated = modules.create(&gpu, "unrelated", &package(&fixture, 2)).unwrap();
        let identity = modules.get(affected).unwrap().identity;
        let mut cache = gpu.pipeline_cache();
        let untouched_render = render(&mut cache, &gpu, &modules, &groups, unrelated).unwrap();
        let untouched_compute = compute(&mut cache, &gpu, &modules, &groups, unrelated).unwrap();
        let core = cache.core();
        let (unrelated_render, unrelated_compute) = {
            let data = core.lock().unwrap();
            (data.render[0].pipeline.clone(), data.compute[0].pipeline.clone())
        };

        let blocked = pending.then(CompilerBlock::new);
        let gpu = gpu.with_pipeline_waiting(!pending);
        let old_render = render(&mut cache, &gpu, &modules, &groups, affected);
        let old_compute = compute(&mut cache, &gpu, &modules, &groups, affected);
        if pending {
            assert!(matches!(old_render, Err(GpuError::PipelineNotReady)));
            assert!(matches!(old_compute, Err(GpuError::PipelineNotReady)));
        } else {
            assert!(old_render.is_ok());
            assert!(old_compute.is_ok());
        }
        let (render_job, compute_job) = {
            let data = core.lock().unwrap();
            assert_eq!(data.render.len(), 2);
            assert_eq!(data.compute.len(), 2);
            (data.render[1].pipeline.clone(), data.compute[1].pipeline.clone())
        };

        let waiter = pending.then(|| {
            let job = render_job.clone();
            let (started, running) = mpsc::channel();
            let waiter = std::thread::spawn(move || {
                started.send(()).unwrap();
                job.get(true)
            });
            running.recv().unwrap();
            waiter
        });
        cache.invalidate_shader(&[affected], &modules);
        if let Some(waiter) = waiter {
            assert!(matches!(waiter.join().unwrap(), Err(GpuError::PipelineNotReady)));
        }
        if let Ok(handle) = old_render {
            assert!(cache.get_render(handle).is_err());
        }
        if let Ok(handle) = old_compute {
            assert!(cache.get_compute(handle).is_err());
        }
        assert!(matches!(render_job.get(true), Err(GpuError::PipelineNotReady)));
        assert!(matches!(compute_job.get(true), Err(GpuError::PipelineNotReady)));
        modules.destroy(affected).unwrap();
        if let Some(blocked) = blocked {
            blocked.release();
            let barrier = Arc::new(crate::pipeline_cache::worker::Compilation::new());
            barrier.enqueue(|| Ok(()));
            barrier.get(true).unwrap();
        }

        assert!(matches!(render_job.get(true), Err(GpuError::PipelineNotReady)));
        assert!(matches!(compute_job.get(true), Err(GpuError::PipelineNotReady)));
        let data = core.lock().unwrap();
        assert_eq!(data.render.len(), 1);
        assert_eq!(data.compute.len(), 1);
        assert!(Arc::ptr_eq(&data.render[0].pipeline, &unrelated_render));
        assert!(Arc::ptr_eq(&data.compute[0].pipeline, &unrelated_compute));
        assert!(
            !data
                .shaders
                .lock()
                .unwrap()
                .entries
                .iter()
                .any(|(key, _)| *key == identity)
        );
        drop(data);
        assert!(cache.get_render(untouched_render).is_ok());
        assert!(cache.get_compute(untouched_compute).is_ok());

        let gpu = gpu.with_pipeline_waiting(true);
        let replacement = modules.create(&gpu, "replacement", &package(&fixture, 3)).unwrap();
        assert_ne!(replacement, affected);
        let next_render = render(&mut cache, &gpu, &modules, &groups, replacement).unwrap();
        let next_compute = compute(&mut cache, &gpu, &modules, &groups, replacement).unwrap();
        assert!(cache.get_render(next_render).is_ok());
        assert!(cache.get_compute(next_compute).is_ok());
        assert_eq!(core.lock().unwrap().render.len(), 2);
        assert_eq!(core.lock().unwrap().compute.len(), 2);
    }
}

#[test]
fn invalidation_keeps_other_view_handles_but_new_requests_recompile() {
    let fixture = Fixture::with_resources();
    let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
    let mut modules = ShaderModuleStore::new();
    let groups = BindGroupStore::new();
    let module = modules.create(&gpu, "shared", &package(&fixture, 1)).unwrap();
    let mut view_a = gpu.pipeline_cache();
    let mut view_b = gpu.pipeline_cache();
    let render_a = render(&mut view_a, &gpu, &modules, &groups, module).unwrap();
    let compute_a = compute(&mut view_a, &gpu, &modules, &groups, module).unwrap();
    let render_b = render(&mut view_b, &gpu, &modules, &groups, module).unwrap();
    let compute_b = compute(&mut view_b, &gpu, &modules, &groups, module).unwrap();
    let shared_render = view_a.get_render(render_a).unwrap();
    let shared_compute = view_a.get_compute(compute_a).unwrap();
    assert_eq!(view_b.get_render(render_b).unwrap(), shared_render);
    assert_eq!(view_b.get_compute(compute_b).unwrap(), shared_compute);
    let before = view_a.statistics();

    view_a.invalidate_shader(&[module], &modules);
    assert!(view_a.get_render(render_a).is_err());
    assert!(view_a.get_compute(compute_a).is_err());
    assert_eq!(view_b.get_render(render_b).unwrap(), shared_render);
    assert_eq!(view_b.get_compute(compute_b).unwrap(), shared_compute);
    let next_render = render(&mut view_b, &gpu, &modules, &groups, module).unwrap();
    let next_compute = compute(&mut view_b, &gpu, &modules, &groups, module).unwrap();
    assert_ne!(next_render, render_b);
    assert_ne!(next_compute, compute_b);
    assert_ne!(view_b.get_render(next_render).unwrap(), shared_render);
    assert_ne!(view_b.get_compute(next_compute).unwrap(), shared_compute);
    assert_eq!(view_b.statistics().render_builds, before.render_builds + 1);
    assert_eq!(view_b.statistics().compute_builds, before.compute_builds + 1);
}

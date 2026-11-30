use super::{Compilation, PipelineCache};
use crate::test_helpers::backend::Fixture;
use crate::{GpuError, api};
use acacia_rhi::{ObjectHandle, ShaderEntryPointId, ShaderHandle, ShaderStage};
use std::{collections::BTreeMap, sync::Arc, sync::mpsc, time::Duration};

struct CompilerBlock {
    release: Option<mpsc::Sender<()>>,
}

impl CompilerBlock {
    fn new() -> Self {
        let entry = Arc::new(Compilation::new());
        let (started, running) = mpsc::channel();
        let (release, released) = mpsc::channel();
        entry.enqueue(move || {
            let _ = started.send(());
            let _ = released.recv();
            Ok(())
        });
        let blocked = Self { release: Some(release) };
        running
            .recv_timeout(Duration::from_secs(30))
            .expect("compiler blocker must start");
        blocked
    }

    fn release(mut self) {
        self.unblock();
    }

    fn unblock(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
    }
}

impl Drop for CompilerBlock {
    fn drop(&mut self) {
        self.unblock();
    }
}

fn shader(fixture: &Fixture, index: u32, stage: ShaderStage) -> api::ShaderModule {
    api::ShaderModule::new(
        ShaderHandle::from_parts(index, 1).unwrap(),
        fixture.raw.clone(),
        BTreeMap::from([(
            (stage, "main".to_owned()),
            ShaderEntryPointId::new(0x4c49_4645, u64::from(index) + 1).unwrap(),
        )]),
        BTreeMap::new(),
        ([0x31 + index as u8; 32], [0x41; 32], [0x51; 32]),
    )
}

#[test]
fn queued_render_compilation_retains_both_shader_modules() {
    let fixture = Fixture::new();
    let gpu = fixture.gpu.clone().with_pipeline_waiting(false);
    let vertex = shader(&fixture, 0, ShaderStage::Vertex);
    let fragment = shader(&fixture, 1, ShaderStage::Fragment);
    let vertex_weak = vertex.downgrade();
    let fragment_weak = fragment.downgrade();
    let binding = gpu
        .create_bind_group_layout(&api::BindGroupLayoutDescriptor {
            label: Some("queued render bindings"),
            entries: &[],
        })
        .unwrap();
    let binding_raw = ObjectHandle::BindGroupLayout(binding.raw());
    let layout = gpu
        .create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("queued render layout"),
            bind_group_layouts: &[Some(&binding)],
            immediate_size: 0,
        })
        .unwrap();
    let blocked = CompilerBlock::new();
    let pending = {
        let _rendering = PipelineCache::rendering();
        gpu.create_render_pipeline(&api::RenderPipelineDescriptor {
            label: Some("queued render lifetime"),
            layout: Some(&layout),
            vertex: api::VertexState {
                module: &vertex,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(api::FragmentState {
                module: &fragment,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets: &[Some(api::ColorTargetState {
                    format: api::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: api::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    assert!(
        matches!(&pending, Err(GpuError::PipelineNotReady)),
        "blocked render compilation must be pending: {pending:?}"
    );
    let compilation = {
        let core = gpu.pipelines.bind(&gpu).unwrap();
        let cache = core.lock().unwrap();
        assert_eq!(cache.render.len(), 1);
        cache.render[0].pipeline.clone()
    };
    drop(vertex);
    drop(fragment);
    drop(layout);
    drop(binding);

    assert!(vertex_weak.is_live(), "queued compile lost its vertex shader");
    assert!(fragment_weak.is_live(), "queued compile lost its fragment shader");
    assert!(!fixture.raw.state().retired.contains(&binding_raw));
    blocked.release();
    let pipeline = compilation.get(true).expect("render compilation succeeds");
    assert!(!vertex_weak.is_live());
    assert!(!fragment_weak.is_live());
    assert!(
        fixture
            .raw
            .state()
            .retired
            .contains(&ObjectHandle::Shader(ShaderHandle::from_parts(0, 1).unwrap()))
    );
    assert!(
        fixture
            .raw
            .state()
            .retired
            .contains(&ObjectHandle::Shader(ShaderHandle::from_parts(1, 1).unwrap()))
    );
    drop(pipeline);
}

#[test]
fn queued_compute_compilation_retains_shader_module() {
    let fixture = Fixture::new();
    let gpu = fixture.gpu.clone().with_pipeline_waiting(false);
    let module = shader(&fixture, 0, ShaderStage::Compute);
    let module_weak = module.downgrade();
    let binding = gpu
        .create_bind_group_layout(&api::BindGroupLayoutDescriptor {
            label: Some("queued compute bindings"),
            entries: &[],
        })
        .unwrap();
    let binding_raw = ObjectHandle::BindGroupLayout(binding.raw());
    let layout = gpu
        .create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("queued compute layout"),
            bind_group_layouts: &[Some(&binding)],
            immediate_size: 0,
        })
        .unwrap();
    let blocked = CompilerBlock::new();
    let pending = {
        let _rendering = PipelineCache::rendering();
        gpu.create_compute_pipeline(&api::ComputePipelineDescriptor {
            label: Some("queued compute lifetime"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    assert!(
        matches!(&pending, Err(GpuError::PipelineNotReady)),
        "blocked compute compilation must be pending: {pending:?}"
    );
    let compilation = {
        let core = gpu.pipelines.bind(&gpu).unwrap();
        let cache = core.lock().unwrap();
        assert_eq!(cache.compute.len(), 1);
        cache.compute[0].pipeline.clone()
    };
    drop(module);
    drop(layout);
    drop(binding);

    assert!(module_weak.is_live(), "queued compile lost its compute shader");
    assert!(!fixture.raw.state().retired.contains(&binding_raw));
    blocked.release();
    let pipeline = compilation.get(true).expect("compute compilation succeeds");
    assert!(!module_weak.is_live());
    assert!(
        fixture
            .raw
            .state()
            .retired
            .contains(&ObjectHandle::Shader(ShaderHandle::from_parts(0, 1).unwrap()))
    );
    drop(pipeline);
}

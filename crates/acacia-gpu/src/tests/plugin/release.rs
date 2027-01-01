use super::*;

#[test]
fn headless_texture_release_drains_dropped_textures_and_preserves_idle_change_stamps() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System};

    use crate::TextureFormat;

    struct Changed([bool; 2]);
    impl Resource for Changed {}

    fn check_changed(
        runtime: Res<'_, RuntimeTextureRegistry>,
        render: Res<'_, RuntimeRenderTextureRegistry>,
        mut out: ResMut<'_, Changed>,
    ) {
        out.0 = [runtime.is_changed(), render.is_changed()];
    }

    let mut app = App::new();
    app.add_resource(RuntimeTextureRegistry::new());
    app.add_resource(RuntimeRenderTextureRegistry::new());
    app.schedule
        .add_frame_end_system_to_set("TextureRelease", drain_dropped_textures_system);
    app.world.insert_resource(Changed([false; 2]));
    let mut reader = check_changed.into_system();
    reader.initialize(&mut app.world);

    let (rt, target) = {
        let mut runtime = app.world.resource_mut::<RuntimeTextureRegistry>();
        let limits = runtime.limits().clone();
        let rt = runtime.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap();
        let target = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(4, 4, TextureFormat::Rgba8UnormSrgb)
            .unwrap();
        (rt, target)
    };
    reader.run(&mut app.world);
    assert_eq!(app.world.resource::<Changed>().0, [true, true]);

    // Idle frame leaves both registries unchanged.
    app.update();
    reader.run(&mut app.world);
    assert_eq!(app.world.resource::<Changed>().0, [false, false]);
    assert!(app.world.resource::<RuntimeTextureRegistry>().get(rt).is_some());
    assert!(
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(target)
            .is_some()
    );

    // Finalizer-queued handles drain cleanly without a TextureStore.
    assert_eq!(
        RuntimeTextureRegistry::queue_finalized(rt),
        crate::FinalizeOutcome::Queued
    );
    assert_eq!(
        RuntimeRenderTextureRegistry::queue_finalized(target),
        crate::FinalizeOutcome::Queued
    );
    app.update();
    assert!(app.world.resource::<RuntimeTextureRegistry>().get(rt).is_none());
    assert!(
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(target)
            .is_none()
    );
}

#[cfg(feature = "compute")]
#[test]
fn headless_compute_release_drains_dropped_shaders_buffers_and_readbacks() {
    use crate::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use crate::{ComputeBufferType, ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage};
    use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};

    let mut app = App::new();
    app.add_resource(ComputeShaderRegistry::new());
    app.add_resource(ComputeBufferRegistry::new());
    app.add_resource(ReadbackRegistry::new());
    app.schedule
        .add_frame_end_system_to_set("ComputeRelease", drain_dropped_compute_objects_system);

    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [5; 32],
            artifact_digest: [5; 32],
            interface_digest: [5; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: std::sync::Arc::from([]),
                backend_abi: std::sync::Arc::from([]),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "main".to_string(),
            id: ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    let metadata = ComputeShaderMetadata::new(
        vec![ComputeKernelDescriptor {
            name: "main".to_string(),
            workgroup_size: [1, 1, 1],
            bindings: Vec::new(),
        }],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    )
    .unwrap();
    let package = ComputeShaderPackage::new(shader, metadata).unwrap();
    let sh = app
        .world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(package);
    let buf = app
        .world
        .resource_mut::<ComputeBufferRegistry>()
        .create(4, 4, ComputeBufferType::Default)
        .unwrap();
    let rb = app.world.resource_mut::<ReadbackRegistry>().request_pending();

    assert_eq!(
        ComputeShaderRegistry::queue_finalized(sh),
        crate::FinalizeOutcome::Queued
    );
    assert_eq!(
        ComputeBufferRegistry::queue_finalized(buf),
        crate::FinalizeOutcome::Queued
    );
    assert_eq!(ReadbackRegistry::queue_finalized(rb), crate::FinalizeOutcome::Queued);

    app.update();

    assert!(app.world.resource::<ComputeShaderRegistry>().get(sh).is_none());
    assert!(app.world.resource::<ComputeBufferRegistry>().get(buf).is_none());
    assert!(app.world.resource::<ReadbackRegistry>().status(rb).is_none());
}

#[cfg(feature = "compute")]
#[test]
fn dropped_compute_shader_marks_only_the_gpu_stores_it_owns() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System};
    use acacia_rhi::{ArtifactFormatId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};

    use crate::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use crate::{ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage};

    struct Changed([bool; 6]);
    impl Resource for Changed {}

    fn check_changed(
        shaders: Res<'_, ComputeShaderRegistry>,
        modules: Res<'_, ShaderModuleStore>,
        bind_groups: Res<'_, BindGroupStore>,
        buffers: Res<'_, BufferStore>,
        textures: Res<'_, TextureStore>,
        pipelines: Res<'_, PipelineCache>,
        mut out: ResMut<'_, Changed>,
    ) {
        out.0 = [
            shaders.is_changed(),
            modules.is_changed(),
            bind_groups.is_changed(),
            buffers.is_changed(),
            textures.is_changed(),
            pipelines.is_changed(),
        ];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let gpu = fixture.gpu.clone();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);
    app.world.insert_resource(Changed([false; 6]));
    let mut reader = check_changed.into_system();
    reader.initialize(&mut app.world);

    let make_package = || {
        let shader = ShaderArtifactPackage::new(
            vec![ShaderDescriptor {
                label: None,
                package_digest: [7; 32],
                artifact_digest: [7; 32],
                interface_digest: [7; 32],
                artifact: ShaderArtifact {
                    backend: gpu.backend().id,
                    format: ArtifactFormatId::new(1).unwrap(),
                    payload: std::sync::Arc::from([]),
                    backend_abi: std::sync::Arc::from([]),
                },
            }],
            vec![ShaderEntryPoint {
                stage: ShaderStage::Compute,
                name: "main".to_string(),
                id: ShaderEntryPointId::new(1, 1).unwrap(),
            }],
            Vec::new(),
        )
        .unwrap();
        let metadata = ComputeShaderMetadata::new(
            vec![ComputeKernelDescriptor {
                name: "main".to_string(),
                workgroup_size: [1, 1, 1],
                bindings: Vec::new(),
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            0,
        )
        .unwrap();
        ComputeShaderPackage::new(shader, metadata).unwrap()
    };

    let cpu_only = app
        .world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(make_package());
    let gpu_backed = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            shaders.load_package(make_package(), &gpu, &mut modules).unwrap()
        })
        .unwrap();

    reader.run(&mut app.world);
    assert_eq!(app.world.resource::<Changed>().0, [true; 6]);

    // Dropping a CPU-only shader marks only ComputeShaderRegistry changed.
    app.world
        .resource::<ComputeShaderRegistry>()
        .dropped_handles()
        .push(cpu_only);
    app.update();
    reader.run(&mut app.world);
    assert_eq!(
        app.world.resource::<Changed>().0,
        [true, false, false, false, false, false],
        "CPU-only compute shader drop must not mark untouched GPU stores changed"
    );

    // Dropping a GPU-backed shader with only a module marks only shader registry,
    // ShaderModuleStore and PipelineCache changed.
    app.world
        .resource::<ComputeShaderRegistry>()
        .dropped_handles()
        .push(gpu_backed);
    app.update();
    reader.run(&mut app.world);
    assert_eq!(
        app.world.resource::<Changed>().0,
        [true, true, false, false, false, true],
        "module-only compute shader drop must not mark BindGroupStore, BufferStore or TextureStore changed"
    );
}

use super::*;
#[cfg(feature = "compute")]
use crate::readback::ReadbackRegistry;
use crate::test_helpers::try_init_gpu;

mod readback_schedule;
mod release;

// The plugin opens its own backend instance in the two tests that build it
// without a device, while the rest of this binary names objects on the shared
// test device. The first physical device enumeration of a fresh Vulkan instance
// unloads the drivers that found no device, and the loader faults in
// `loader_get_icd_and_device` when another device names an object meanwhile, so
// each of those tests runs alone in a child process.
const OWN_PROCESS_ENV: &str = "ACACIA_GPU_PLUGIN_TEST_OWN_PROCESS";

// True in the child, which runs the test body; the parent runs the child and
// checks that it passed exactly this test.
fn in_child_process(test: &str) -> bool {
    if std::env::var_os(OWN_PROCESS_ENV).is_some() {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("plugin::tests::{test}")])
        .env(OWN_PROCESS_ENV, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(" 1 passed;"),
        "{test} failed in its own process ({}):\n{stdout}{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

#[test]
fn plugin_inserts_only_rendering_resources() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());

    let _ = app.world.resource::<GpuDevice>();
    let _ = app.world.resource::<GraphicsRuntimeInfo>();
    let _ = app.world.resource::<BufferStore>();
    let _ = app.world.resource::<FrameUploadBatch>();
    let _ = app.world.resource::<BufferPool>();
    let _ = app.world.resource::<TextureStore>();
    let _ = app.world.resource::<TexturePool>();
    let _ = app.world.resource::<SamplerCache>();
    let _ = app.world.resource::<ShaderModuleStore>();
    let _ = app.world.resource::<BindGroupStore>();
    let _ = app.world.resource::<PipelineCache>();
    let _ = app.world.resource::<RuntimeTextureRegistry>();
    let _ = app.world.resource::<RuntimeRenderTextureRegistry>();
    let _ = app.world.resource::<crate::readback::TextureReadbackQueue>();
    #[cfg(feature = "compute")]
    {
        assert!(app.world.get_resource::<ComputeShaderRegistry>().is_none());
        assert!(app.world.get_resource::<ComputeBufferRegistry>().is_none());
        assert!(app.world.get_resource::<ComputeDispatchQueue>().is_none());
        assert!(app.world.get_resource::<ReadbackRegistry>().is_none());
    }
}

#[cfg(feature = "compute")]
#[test]
fn compute_plugin_installs_compute_and_readback_resources() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let _ = app.world.resource::<ComputeShaderRegistry>();
    let _ = app.world.resource::<ComputeBufferRegistry>();
    let _ = app.world.resource::<ComputeDispatchQueue>();
    let _ = app.world.resource::<ReadbackRegistry>();
    app.update();
}

#[cfg(feature = "compute")]
#[test]
fn compute_plugin_keeps_a_readback_registry_rendering_installed() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    let mut readbacks = ReadbackRegistry::new();
    let pending = readbacks.request_pending();
    app.add_resource(readbacks);

    app.add_plugin(GpuComputePlugin);

    assert_eq!(
        app.world.resource::<ReadbackRegistry>().status(pending),
        Some(crate::readback::ReadbackStatus::Pending)
    );
}

#[cfg(feature = "compute")]
#[test]
fn compute_plugin_destroys_the_dropped_compute_shaders_and_buffers() {
    use crate::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use crate::{ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage};
    use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};

    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [1; 32],
            interface_digest: [1; 32],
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
    let kernel = ComputeKernelDescriptor {
        name: "main".to_string(),
        workgroup_size: [1, 1, 1],
        bindings: Vec::new(),
    };
    let metadata = ComputeShaderMetadata::new(
        vec![kernel],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    )
    .unwrap();
    let package = ComputeShaderPackage::new(shader, metadata).unwrap();
    let (kept_shader, dropped_shader) = {
        let mut shaders = app.world.resource_mut::<ComputeShaderRegistry>();
        let kept = shaders.register_package(package.clone());
        let dropped = shaders.register_package(package);
        shaders.dropped_handles().push(dropped);
        (kept, dropped)
    };
    let (kept_buffer, dropped_buffer) = {
        let mut buffers = app.world.resource_mut::<ComputeBufferRegistry>();
        let kept = buffers.create(1, 4).unwrap();
        let dropped = buffers.create(1, 4).unwrap();
        buffers.dropped_handles().push(dropped);
        (kept, dropped)
    };

    app.update();

    let shaders = app.world.resource::<ComputeShaderRegistry>();
    assert!(shaders.get(kept_shader).is_some());
    assert!(shaders.get(dropped_shader).is_none());
    assert!(shaders.dropped_handles().take().is_empty());
    let buffers = app.world.resource::<ComputeBufferRegistry>();
    assert!(buffers.get(kept_buffer).is_some());
    assert!(buffers.get(dropped_buffer).is_none());
    assert!(buffers.dropped_handles().take().is_empty());
}

#[cfg(feature = "compute")]
#[test]
fn compute_dispatch_skips_destroyed_texture_logs_once_and_runs_next_dispatch() {
    use std::sync::{Arc, Mutex};

    use crate::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use crate::compute_shader::ComputeTextureLayout;
    use crate::compute_shader::dispatch::{ComputeDispatchSize, PendingDispatch};
    use crate::{ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage, TextureFormat};
    use acacia_rhi::{
        ArtifactFormatId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage, TextureSampleClass,
    };

    #[derive(Clone, Default)]
    struct ErrorCounter(Arc<Mutex<Vec<String>>>);

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ErrorCounter {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
            if *event.metadata().level() == tracing::Level::ERROR {
                let mut text = String::new();
                struct Visitor<'a>(&'a mut String);
                impl tracing::field::Visit for Visitor<'_> {
                    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                        use std::fmt::Write;
                        let _ = write!(self.0, "{}={value:?} ", field.name());
                    }
                }
                event.record(&mut Visitor(&mut text));
                self.0.lock().unwrap().push(text);
            }
        }
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let make_package = |bindings: &[u32], textures: Vec<ComputeTextureLayout>| {
        let shader = ShaderArtifactPackage::new(
            vec![ShaderDescriptor {
                label: None,
                package_digest: [9; 32],
                artifact_digest: [9; 32],
                interface_digest: [9; 32],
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
                bindings: bindings.to_vec(),
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            textures,
            Vec::new(),
            0,
        )
        .unwrap();
        ComputeShaderPackage::new(shader, metadata).unwrap()
    };

    let (broken_shader, ok_shader) = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            let broken = shaders
                .load_package(
                    make_package(
                        &[0],
                        vec![ComputeTextureLayout {
                            name: "source".to_string(),
                            binding: 0,
                            sample_type: TextureSampleClass::Float,
                        }],
                    ),
                    &gpu,
                    &mut modules,
                )
                .unwrap();
            let ok = shaders
                .load_package(make_package(&[], Vec::new()), &gpu, &mut modules)
                .unwrap();
            (broken, ok)
        })
        .unwrap();
    let tex = {
        let mut rt = app.world.resource_mut::<RuntimeTextureRegistry>();
        let limits = rt.limits().clone();
        rt.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap()
    };
    let (source, broken_kernel, ok_kernel) = {
        let shaders = app.world.resource::<ComputeShaderRegistry>();
        (
            shaders.input(broken_shader, "source").unwrap(),
            shaders.kernel(broken_shader, "main").unwrap(),
            shaders.kernel(ok_shader, "main").unwrap(),
        )
    };
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            broken_shader,
            source,
            acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeTexture(
                tex.value()
            ))
        ),
        Ok(())
    );
    assert!(
        app.world
            .resource::<ComputeShaderRegistry>()
            .check_kernel(broken_shader, broken_kernel)
            .is_ok()
    );

    let errors = ErrorCounter::default();
    let subscriber = tracing_subscriber::Layer::with_subscriber(errors.clone(), tracing_subscriber::registry());
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        for frame in 0..3 {
            {
                let mut queue = app.world.resource_mut::<ComputeDispatchQueue>();
                queue.push(PendingDispatch {
                    shader_handle: broken_shader,
                    kernel: broken_kernel,
                    size: ComputeDispatchSize::Groups([1, 1, 1]),
                });
                queue.push(PendingDispatch {
                    shader_handle: ok_shader,
                    kernel: ok_kernel,
                    size: ComputeDispatchSize::Groups([2, 1, 1]),
                });
            }
            if frame == 0 {
                assert!(app.world.resource_mut::<RuntimeTextureRegistry>().destroy(tex));
            }
            app.update();
        }
    });

    let dispatched = fixture
        .raw
        .state()
        .compute
        .iter()
        .filter_map(|command| match command {
            acacia_rhi::ComputeCommand::DispatchWorkgroups(groups) => Some(*groups),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(dispatched, vec![[2, 1, 1], [2, 1, 1], [2, 1, 1]]);
    assert_eq!(errors.0.lock().unwrap().len(), 1, "{:?}", errors.0.lock().unwrap());
}

#[test]
fn plugin_destroys_dropped_runtime_and_render_textures_once() {
    use crate::TextureFormat;

    let fixture = crate::test_helpers::backend::Fixture::new();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    let (kept_rt, dropped_rt) = {
        let mut reg = app.world.resource_mut::<RuntimeTextureRegistry>();
        let limits = reg.limits().clone();
        let kept = reg.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap();
        let dropped = reg.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap();
        reg.dropped_handles().push(dropped);
        reg.dropped_handles().push(dropped);
        (kept, dropped)
    };
    let (kept_target, dropped_target) = {
        let mut reg = app.world.resource_mut::<RuntimeRenderTextureRegistry>();
        let kept = reg.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        let dropped = reg.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        reg.dropped_handles().push(dropped);
        reg.dropped_handles().push(dropped);
        (kept, dropped)
    };

    app.update();

    let (reused_rt, reused_target) = {
        let mut rt_reg = app.world.resource_mut::<RuntimeTextureRegistry>();
        let limits = rt_reg.limits().clone();
        assert!(rt_reg.get(kept_rt).is_some());
        assert!(rt_reg.get(dropped_rt).is_none());
        assert!(rt_reg.dropped_handles().take().is_empty());
        let reused_rt = rt_reg.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap();
        assert!(rt_reg.get(dropped_rt).is_none());
        rt_reg.dropped_handles().push(dropped_rt);

        let mut target_reg = app.world.resource_mut::<RuntimeRenderTextureRegistry>();
        assert!(target_reg.get(kept_target).is_some());
        assert!(target_reg.get(dropped_target).is_none());
        assert!(target_reg.dropped_handles().take().is_empty());
        let reused_target = target_reg.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        assert!(target_reg.get(dropped_target).is_none());
        target_reg.dropped_handles().push(dropped_target);
        (reused_rt, reused_target)
    };

    app.update();

    assert!(app.world.resource::<RuntimeTextureRegistry>().get(reused_rt).is_some());
    assert!(
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(reused_target)
            .is_some()
    );
}

#[test]
fn empty_texture_readback_queue_leaves_change_stamps_alone() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};

    use crate::TextureFormat;
    use crate::readback::TextureReadbackQueue;

    struct Written([bool; 2]);
    impl Resource for Written {}

    fn read_written(
        queue: Res<'_, TextureReadbackQueue>,
        runtime_render_textures: Res<'_, RuntimeRenderTextureRegistry>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [queue.is_changed(), runtime_render_textures.is_changed()];
    }

    let fixture = crate::test_helpers::backend::Fixture::new();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    let _handle = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    app.world.insert_resource(Written([false; 2]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true, true]);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false],
        "empty queue must not mark TextureReadbackQueue or RuntimeRenderTextureRegistry changed"
    );
}

#[test]
fn idle_frames_leave_gpu_pool_store_and_upload_change_stamps_alone() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};

    struct Written([bool; 7]);
    impl Resource for Written {}

    #[allow(clippy::too_many_arguments)]
    fn read_written(
        texture_pool: Res<'_, TexturePool>,
        texture_store: Res<'_, TextureStore>,
        buffer_pool: Res<'_, BufferPool>,
        buffer_store: Res<'_, BufferStore>,
        uploads: Res<'_, FrameUploadBatch>,
        runtime_textures: Res<'_, RuntimeTextureRegistry>,
        runtime_render_textures: Res<'_, RuntimeRenderTextureRegistry>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [
            texture_pool.is_changed(),
            texture_store.is_changed(),
            buffer_pool.is_changed(),
            buffer_store.is_changed(),
            uploads.is_changed(),
            runtime_textures.is_changed(),
            runtime_render_textures.is_changed(),
        ];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    app.world.insert_resource(Written([false; 7]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true; 7]);
    for frame in 1..=2 {
        app.update();
        assert_eq!(
            written(&mut app.world),
            [false; 7],
            "idle frame {frame} must not mark pools, stores, uploads, or texture registries changed"
        );
    }
}

#[test]
fn aging_pooled_textures_and_buffers_only_mark_stores_changed_on_eviction() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};
    use acacia_rhi::{
        BufferDescriptor, BufferUsages, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    };

    struct Written([bool; 4]);
    impl Resource for Written {}

    fn read_written(
        texture_pool: Res<'_, TexturePool>,
        texture_store: Res<'_, TextureStore>,
        buffer_pool: Res<'_, BufferPool>,
        buffer_store: Res<'_, BufferStore>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [
            texture_pool.is_changed(),
            texture_store.is_changed(),
            buffer_pool.is_changed(),
            buffer_store.is_changed(),
        ];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let gpu = fixture.gpu.clone();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());

    let tex_desc = TextureDescriptor::new(
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
    );
    let buf_desc = BufferDescriptor::labeled("pooled_idle_check", 64, BufferUsages::UNIFORM | BufferUsages::COPY_DST);

    let tex_handle = app
        .world
        .resource_scope::<TexturePool, _>(|world, mut pool| {
            let mut textures = world.resource_mut::<TextureStore>();
            let handle = pool.acquire(&mut textures, &gpu, &tex_desc);
            pool.release(handle);
            handle
        })
        .unwrap();
    let buf_handle = app
        .world
        .resource_scope::<BufferPool, _>(|world, mut pool| {
            let mut buffers = world.resource_mut::<BufferStore>();
            let handle = pool.acquire(&mut buffers, &gpu, &buf_desc);
            pool.release(handle);
            handle
        })
        .unwrap();

    app.world.insert_resource(Written([false; 4]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true, true, true, true]);

    // Frames 1..=3 age idle_frames (1, 2, 3 <= 3): pools age, stores stay unchanged.
    for frame in 1..=3 {
        app.update();
        assert_eq!(
            written(&mut app.world),
            [true, false, true, false],
            "aging frame {frame} must not mark TextureStore or BufferStore changed"
        );
        assert_eq!(app.world.resource::<TexturePool>().available_count(), 1);
        assert_eq!(app.world.resource::<BufferPool>().available_count(), 1);
        assert!(app.world.resource::<TextureStore>().view(tex_handle).is_ok());
        assert!(app.world.resource::<BufferStore>().get(buf_handle).is_ok());
    }

    // Frame 4 exceeds max_idle_frames (4 > 3): both handles are evicted and destroyed.
    app.update();
    assert_eq!(
        written(&mut app.world),
        [true, true, true, true],
        "eviction frame must mark both pools and stores changed"
    );
    assert_eq!(app.world.resource::<TexturePool>().available_count(), 0);
    assert_eq!(app.world.resource::<BufferPool>().available_count(), 0);
    assert!(app.world.resource::<TextureStore>().view(tex_handle).is_err());
    assert!(app.world.resource::<BufferStore>().get(buf_handle).is_err());

    // Frame 5 is idle again: nothing is marked changed.
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false, false, false],
        "post-eviction idle frame must leave pools and stores unchanged"
    );
}

#[test]
fn dropped_cpu_only_or_stale_textures_leave_texture_store_unchanged() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};

    use crate::TextureFormat;

    struct Written([bool; 3]);
    impl Resource for Written {}

    fn read_written(
        runtime_textures: Res<'_, RuntimeTextureRegistry>,
        runtime_render_textures: Res<'_, RuntimeRenderTextureRegistry>,
        textures: Res<'_, TextureStore>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [
            runtime_textures.is_changed(),
            runtime_render_textures.is_changed(),
            textures.is_changed(),
        ];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let gpu = fixture.gpu.clone();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());

    let cpu_rt = {
        let mut reg = app.world.resource_mut::<RuntimeTextureRegistry>();
        let limits = reg.limits().clone();
        reg.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap()
    };
    let (gpu_rt, rt_backing_id) = app
        .world
        .resource_scope::<RuntimeTextureRegistry, _>(|world, mut reg| {
            let limits = reg.limits().clone();
            let handle = reg.create(4, 4, TextureFormat::Rgba8Unorm, &limits).unwrap();
            let mut textures = world.resource_mut::<TextureStore>();
            let backing = reg.ensure_gpu_texture(handle, &gpu, &mut textures).unwrap();
            (handle, backing)
        })
        .unwrap();
    let cpu_target = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let (gpu_target, backing_id) = app
        .world
        .resource_scope::<RuntimeRenderTextureRegistry, _>(|world, mut reg| {
            let mut textures = world.resource_mut::<TextureStore>();
            let handle = reg
                .create_with_gpu(4, 4, TextureFormat::Rgba8UnormSrgb, &gpu, &mut textures)
                .unwrap();
            let backing = reg.get(handle).unwrap().state.color_texture.unwrap();
            (handle, backing)
        })
        .unwrap();

    app.world.insert_resource(Written([false; 3]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true, true, true]);

    app.world
        .resource::<RuntimeTextureRegistry>()
        .dropped_handles()
        .push(cpu_rt);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [true, false, false],
        "dropping a CPU-only runtime texture must not mark TextureStore changed"
    );

    app.world
        .resource::<RuntimeTextureRegistry>()
        .dropped_handles()
        .push(cpu_rt);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false, false],
        "dropping an already-destroyed runtime texture must mark nothing changed"
    );

    app.world
        .resource::<RuntimeTextureRegistry>()
        .dropped_handles()
        .push(gpu_rt);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [true, false, true],
        "dropping a GPU-backed runtime texture must destroy its backing texture"
    );
    assert!(app.world.resource::<TextureStore>().view(rt_backing_id).is_err());

    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(cpu_target);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, true, false],
        "dropping a CPU-only render texture must not mark TextureStore changed"
    );

    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(cpu_target);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false, false],
        "dropping an already-destroyed render texture must mark nothing changed"
    );

    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(gpu_target);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, true, true],
        "dropping a GPU-backed render texture must destroy its backing texture"
    );
    assert!(app.world.resource::<TextureStore>().view(backing_id).is_err());
}

#[test]
fn flush_frame_uploads_marks_batch_changed_only_when_non_empty() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};
    use acacia_rhi::{BufferDescriptor, BufferUsages};

    struct Written([bool; 2]);
    impl Resource for Written {}

    fn read_written(
        uploads: Res<'_, FrameUploadBatch>,
        buffers: Res<'_, BufferStore>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [uploads.is_changed(), buffers.is_changed()];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let gpu = fixture.gpu.clone();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());

    let desc = BufferDescriptor::labeled("upload_idle_check", 16, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
    let handle = app.world.resource_mut::<BufferStore>().create(&gpu, &desc);

    app.world.insert_resource(Written([false; 2]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true, true]);

    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false],
        "empty FrameUploadBatch must not be marked changed on idle frames"
    );

    app.world.resource_scope::<FrameUploadBatch, _>(|world, mut uploads| {
        let buffers = world.resource::<BufferStore>();
        uploads.write(&buffers, handle, 0, &[1u8; 16]).unwrap();
    });
    assert_eq!(written(&mut app.world), [true, false]);

    app.update();
    assert_eq!(
        written(&mut app.world),
        [true, false],
        "non-empty FrameUploadBatch must submit and mark only the batch changed"
    );
    assert!(app.world.resource::<FrameUploadBatch>().is_empty());

    app.update();
    assert_eq!(
        written(&mut app.world),
        [false, false],
        "subsequent idle frame after flush must leave FrameUploadBatch unchanged"
    );
}

#[cfg(feature = "compute")]
#[test]
fn idle_compute_plugin_frames_leave_compute_and_store_change_stamps_alone() {
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::{Resource, System, World};

    struct Written([bool; 10]);
    impl Resource for Written {}

    #[allow(clippy::too_many_arguments)]
    fn read_written(
        queue: Res<'_, ComputeDispatchQueue>,
        buffer_readbacks: Res<'_, BufferReadbackQueue>,
        readbacks: Res<'_, ReadbackRegistry>,
        shaders: Res<'_, ComputeShaderRegistry>,
        compute_buffers: Res<'_, ComputeBufferRegistry>,
        shader_modules: Res<'_, ShaderModuleStore>,
        bind_groups: Res<'_, BindGroupStore>,
        buffers: Res<'_, BufferStore>,
        textures: Res<'_, TextureStore>,
        pipelines: Res<'_, PipelineCache>,
        mut written: ResMut<'_, Written>,
    ) {
        written.0 = [
            queue.is_changed(),
            buffer_readbacks.is_changed(),
            readbacks.is_changed(),
            shaders.is_changed(),
            compute_buffers.is_changed(),
            shader_modules.is_changed(),
            bind_groups.is_changed(),
            buffers.is_changed(),
            textures.is_changed(),
            pipelines.is_changed(),
        ];
    }

    let fixture = crate::test_helpers::backend::Fixture::with_resources();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    app.add_plugin(GpuComputePlugin);
    app.world.insert_resource(Written([false; 10]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut app.world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    assert_eq!(written(&mut app.world), [true; 10]);
    app.update();
    assert_eq!(
        written(&mut app.world),
        [false; 10],
        "idle compute frame must leave compute registries, readback queues and GPU stores unchanged"
    );
}

#[test]
fn evict_system_runs_without_panic() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.update();
}

#[test]
fn try_build_reports_failure_or_inserts_resources() {
    if !in_child_process("try_build_reports_failure_or_inserts_resources") {
        return;
    }
    if try_init_gpu().is_none() {
        return;
    }
    let mut app = App::new();
    let mut config = GraphicsConfig::default();
    config.requirements.required.limits.max_buffer_size = u64::MAX;
    app.add_resource(config);

    assert!(GpuPlugin::try_build(&mut app).is_err());
    assert!(app.world.get_resource::<GpuDevice>().is_none());
    assert!(app.world.get_resource::<BufferStore>().is_none());
}

#[test]
fn plugin_preserves_an_injected_device_and_stores() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());

    GpuPlugin::try_build(&mut app).expect("an injected GPU should satisfy the plugin");

    assert_eq!(app.world.resource::<GpuDevice>().adapter_info(), gpu.adapter_info());
    assert_eq!(
        app.world.resource::<GraphicsRuntimeInfo>().adapter(),
        gpu.adapter_info()
    );
    let _ = app.world.resource::<TextureStore>();
    let _ = app.world.resource::<BufferStore>();
}

#[test]
fn plugin_build_panics_when_gpu_requirements_cannot_be_met() {
    if !in_child_process("plugin_build_panics_when_gpu_requirements_cannot_be_met") {
        return;
    }
    let mut app = App::new();
    let mut config = GraphicsConfig::default();
    config.requirements.required.limits.max_buffer_size = u64::MAX;
    app.add_resource(config);

    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        <GpuPlugin as Plugin>::build(&GpuPlugin, &mut app);
    }));

    assert!(failure.is_err());
    assert!(app.world.get_resource::<GpuDevice>().is_none());
    assert!(app.world.get_resource::<BufferStore>().is_none());
}

#[test]
fn required_gpu_probe_returns_a_device_with_evidence() {
    use crate::test_helpers::{GpuProbeEvidence, GpuRequirement, gpu_probe_evidence, gpu_requirement};
    match (gpu_requirement(), try_init_gpu(), gpu_probe_evidence()) {
        (GpuRequirement::Required, gpu, evidence) => {
            let gpu = gpu.expect("ACACIA_REQUIRE_GPU=1 requires try_init_gpu to return a device");
            assert!(matches!(evidence, Some(GpuProbeEvidence::Available(_))));
            assert!(!gpu.adapter_info().name.is_empty());
        }
        (GpuRequirement::Optional, Some(gpu), evidence) => {
            assert!(matches!(evidence, Some(GpuProbeEvidence::Available(_))));
            assert!(!gpu.adapter_info().name.is_empty());
        }
        (GpuRequirement::Optional, None, evidence) => {
            assert!(matches!(evidence, Some(GpuProbeEvidence::Unavailable(_))));
        }
    }
}

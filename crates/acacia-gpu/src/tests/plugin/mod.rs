use super::*;
use crate::test_helpers::try_init_gpu;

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
    let _ = app.world.resource::<Tex2DRegistry>();
    let _ = app.world.resource::<RenderTextureRegistry>();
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

    assert_eq!(
        app.world.resource::<GpuDevice>().adapter_info(),
        gpu.adapter_info()
    );
    assert_eq!(
        app.world.resource::<GraphicsRuntimeInfo>().adapter(),
        gpu.adapter_info()
    );
    let _ = app.world.resource::<TextureStore>();
    let _ = app.world.resource::<BufferStore>();
}

#[test]
fn plugin_build_panics_when_gpu_requirements_cannot_be_met() {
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

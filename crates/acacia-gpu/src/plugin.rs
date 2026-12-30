use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::Phase;
use acacia_ecs::system::param::Res;
use acacia_ecs::system::param::ResMut;

use crate::GraphicsConfig;
use crate::bind_group_store::BindGroupStore;
use crate::buffer_pool::BufferPool;
use crate::buffer_store::BufferStore;
#[cfg(feature = "compute")]
use crate::compute_buffer::ComputeBufferRegistry;
#[cfg(feature = "compute")]
use crate::compute_shader::ComputeShaderRegistry;
#[cfg(feature = "compute")]
use crate::compute_shader::dispatch::{ComputeDispatchContext, ComputeDispatchQueue, execute_single_dispatch};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::frame_upload_batch::FrameUploadBatch;
#[cfg(any(feature = "compute", test))]
use crate::pipeline_cache::PipelineCache;
use crate::readback::{TextureReadbackQueue, execute_texture_readbacks};
use crate::render_texture::RenderTextureRegistry;
use crate::runtime_info::GraphicsRuntimeInfo;
use crate::runtime_texture::RuntimeTextureRegistry;
use crate::sampler_cache::SamplerCache;
use crate::shader_module_store::ShaderModuleStore;
use crate::texture_pool::TexturePool;
use crate::texture_store::TextureStore;

pub struct GpuPlugin;

impl GpuPlugin {
    /// Initialize GPU resources and return an error instead of panicking when
    /// no suitable adapter/device is available.
    pub fn try_build(app: &mut App) -> Result<(), GpuError> {
        if app.world.get_resource::<GpuDevice>().is_some() {
            return Ok(());
        }
        let gpu = match app.world.get_resource::<GraphicsConfig>().map(|config| config.clone()) {
            Some(config) => GpuDevice::new_with_config(&config)?,
            None => GpuDevice::new(None)?,
        };
        Self::insert_resources(app, gpu);
        Ok(())
    }

    pub fn insert_device(app: &mut App, gpu: GpuDevice) {
        Self::insert_resources(app, gpu);
    }

    fn insert_resources(app: &mut App, gpu: GpuDevice) {
        app.add_resource(GraphicsRuntimeInfo::from_device(&gpu));
        app.add_resource(gpu);
        Self::insert_gpu_stores(app);
    }

    fn insert_gpu_stores(app: &mut App) {
        app.add_resource(BufferStore::new());
        app.add_resource(FrameUploadBatch::new());
        app.add_resource(BufferPool::new());
        app.add_resource(TextureStore::new());
        app.add_resource(TexturePool::new());
        app.add_resource(SamplerCache::new());
        app.add_resource(ShaderModuleStore::new());
        app.add_resource(BindGroupStore::new());
        let pipelines = app.world.resource::<GpuDevice>().pipeline_cache();
        let limits = app.world.resource::<GpuDevice>().limits().clone();
        app.add_resource(pipelines);
        app.add_resource(RuntimeTextureRegistry::with_limits(limits.clone()));
        app.add_resource(RenderTextureRegistry::with_limits(limits));
        app.add_resource(TextureReadbackQueue::new());
        app.add_system(Phase::PreRender, texture_pool_evict_system);
        app.add_system(Phase::PreRender, buffer_pool_evict_system);
        app.schedule
            .add_system_to_set(Phase::Render, "FlushFrameUploads", flush_frame_uploads_system);
        app.schedule
            .add_system_to_set(Phase::PostRender, "TextureReadback", execute_texture_readbacks_system);
        app.schedule
            .add_system_to_set(Phase::PostRender, "TextureRelease", destroy_dropped_textures_system);
        app.schedule
            .configure_set_order(Phase::PostRender, "TextureReadback", "TextureRelease");
    }
}

#[cfg(feature = "compute")]
pub struct GpuComputePlugin;

#[cfg(feature = "compute")]
impl Plugin for GpuComputePlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world.get_resource::<GpuDevice>().is_some(),
            "GpuComputePlugin requires GpuPlugin to be installed first"
        );
        assert!(
            app.world.get_resource::<ShaderModuleStore>().is_some()
                && app.world.get_resource::<SamplerCache>().is_some()
                && app.world.get_resource::<BindGroupStore>().is_some()
                && app.world.get_resource::<BufferStore>().is_some()
                && app.world.get_resource::<TextureStore>().is_some()
                && app.world.get_resource::<RuntimeTextureRegistry>().is_some()
                && app.world.get_resource::<RenderTextureRegistry>().is_some()
                && app.world.get_resource::<PipelineCache>().is_some(),
            "GpuComputePlugin requires the stores installed by GpuPlugin"
        );
        assert!(
            app.world.get_resource::<ComputeShaderRegistry>().is_none()
                && app.world.get_resource::<ComputeBufferRegistry>().is_none()
                && app.world.get_resource::<ComputeDispatchQueue>().is_none(),
            "GpuComputePlugin was installed more than once"
        );

        app.add_resource(ComputeShaderRegistry::new());
        app.add_resource(ComputeBufferRegistry::new());
        app.add_resource(ComputeDispatchQueue::new());
        // Screen capture shares the registry, so rendering may have
        // installed it already.
        if app.world.get_resource::<crate::readback::ReadbackRegistry>().is_none() {
            app.add_resource(crate::readback::ReadbackRegistry::new());
        }
        app.schedule
            .add_system_to_set(Phase::PreRender, "ComputeDispatch", compute_dispatch_system);
        app.schedule
            .configure_set_order(Phase::PreRender, "ComputeDispatch", "FrustumCull");
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ComputeRelease",
            destroy_dropped_compute_objects_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "ComputeDispatch", "ComputeRelease");
    }
}

impl Plugin for GpuPlugin {
    fn build(&self, app: &mut App) {
        Self::try_build(app).unwrap_or_else(|error| panic!("GPU plugin initialization failed: {error}"));
    }
}

fn texture_pool_evict_system(mut pool: ResMut<TexturePool>, mut textures: ResMut<TextureStore>) {
    // Avoid dereferencing `ResMut` on idle or aging-only frames so change
    // detection only triggers when a pool ages or a texture is evicted.
    if pool.available_count() == 0 {
        return;
    }
    let evicted = pool.collect_stale(3);
    if evicted.is_empty() {
        return;
    }
    for handle in evicted {
        let _ = textures.destroy(handle);
    }
}

fn buffer_pool_evict_system(mut pool: ResMut<BufferPool>, mut buffers: ResMut<BufferStore>) {
    // Avoid dereferencing `ResMut` on idle or aging-only frames so change
    // detection only triggers when a pool ages or a buffer is evicted.
    if pool.available_count() == 0 {
        return;
    }
    let evicted = pool.collect_stale(3);
    if evicted.is_empty() {
        return;
    }
    for handle in evicted {
        let _ = buffers.destroy(handle);
    }
}

fn flush_frame_uploads_system(gpu: Res<GpuDevice>, mut uploads: ResMut<FrameUploadBatch>) {
    // Avoid dereferencing `ResMut` when nothing is queued so idle frames do
    // not mark `FrameUploadBatch` changed.
    if uploads.is_empty() {
        return;
    }
    uploads.submit(&gpu).expect("validated frame buffer uploads");
}

/// Submit queued script render texture readbacks before dropped textures are
/// released.
fn execute_texture_readbacks_system(
    mut queue: ResMut<TextureReadbackQueue>,
    mut render_textures: ResMut<RenderTextureRegistry>,
    gpu: Res<GpuDevice>,
    mut textures: ResMut<TextureStore>,
) {
    // Avoid dereferencing `ResMut` when nothing is queued so idle frames do
    // not mark these resources changed.
    if queue.is_empty() {
        return;
    }
    execute_texture_readbacks(&mut queue, &mut render_textures, &gpu, &mut textures);
}

/// Destroy the runtime and render textures whose owners dropped them since
/// the last frame, after rendering finishes.
fn destroy_dropped_textures_system(
    mut runtime_textures: ResMut<RuntimeTextureRegistry>,
    mut render_textures: ResMut<RenderTextureRegistry>,
    mut textures: ResMut<TextureStore>,
) {
    for handle in runtime_textures.dropped_handles().take() {
        if runtime_textures.get(handle).is_none() {
            continue;
        }
        if let Some(Some(gpu_texture)) = runtime_textures.remove_entry(handle) {
            let _ = textures.destroy(gpu_texture);
        }
    }
    for handle in render_textures.dropped_handles().take() {
        if render_textures.get(handle).is_none() {
            continue;
        }
        if let Some(gpu_textures) = render_textures.remove_entry(handle) {
            for gpu_texture in gpu_textures.into_iter().flatten() {
                let _ = textures.destroy(gpu_texture);
            }
        }
    }
}

#[cfg(feature = "compute")]
type ComputeDispatchSystemParams<'w> = (
    Res<'w, GpuDevice>,
    Res<'w, ShaderModuleStore>,
    Res<'w, SamplerCache>,
    ResMut<'w, ComputeDispatchQueue>,
    ResMut<'w, ComputeShaderRegistry>,
    ResMut<'w, ComputeBufferRegistry>,
    ResMut<'w, BindGroupStore>,
    ResMut<'w, BufferStore>,
    ResMut<'w, TextureStore>,
    ResMut<'w, RuntimeTextureRegistry>,
    ResMut<'w, RenderTextureRegistry>,
    ResMut<'w, PipelineCache>,
);

#[cfg(feature = "compute")]
fn compute_dispatch_system(params: ComputeDispatchSystemParams<'_>) {
    let (
        gpu,
        shader_modules,
        sampler_cache,
        queue,
        shaders,
        compute_buffers,
        bind_groups,
        buffer_store,
        texture_store,
        runtime_textures,
        render_textures,
        pipeline_cache,
    ) = params;
    // Avoid dereferencing `ResMut` when nothing is queued so idle frames do
    // not mark these resources changed.
    if queue.is_empty() {
        return;
    }
    let mut queue = queue;
    let mut shaders = shaders;
    let mut compute_buffers = compute_buffers;
    let mut bind_groups = bind_groups;
    let mut buffer_store = buffer_store;
    let mut texture_store = texture_store;
    let mut runtime_textures = runtime_textures;
    let mut render_textures = render_textures;
    let mut pipeline_cache = pipeline_cache;
    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &shader_modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        render_textures: &mut render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };

    for dispatch in queue.drain() {
        if let Err(error) = execute_single_dispatch(&dispatch, &mut shaders, &mut compute_buffers, &mut context)
            && shaders.record_dispatch_error(dispatch.shader_handle, &error)
        {
            tracing::error!(
                shader = dispatch.shader_handle.value(),
                kernel = dispatch.kernel_index,
                %error,
                "compute dispatch skipped"
            );
        }
    }
}

#[cfg(feature = "compute")]
type ComputeReleaseSystemParams<'w> = (
    ResMut<'w, ComputeShaderRegistry>,
    ResMut<'w, ComputeBufferRegistry>,
    ResMut<'w, ShaderModuleStore>,
    ResMut<'w, BindGroupStore>,
    ResMut<'w, BufferStore>,
    ResMut<'w, TextureStore>,
    ResMut<'w, PipelineCache>,
);

/// Destroy the compute shaders, buffers and replaced asset textures whose
/// owners dropped or replaced them since the last frame, after that frame's
/// dispatches ran.
#[cfg(feature = "compute")]
fn destroy_dropped_compute_objects_system(params: ComputeReleaseSystemParams<'_>) {
    let (
        mut shaders,
        mut compute_buffers,
        mut shader_modules,
        mut bind_groups,
        mut buffer_store,
        mut texture_store,
        mut pipelines,
    ) = params;
    let dropped_shaders = shaders.dropped_handles().take();
    let dropped_buffers = compute_buffers.dropped_handles().take();
    let has_retired = shaders.has_retired_textures();
    if dropped_shaders.is_empty() && dropped_buffers.is_empty() && !has_retired {
        return;
    }
    for handle in dropped_shaders {
        shaders.destroy_with_gpu_resources(
            handle,
            &mut shader_modules,
            Some(&mut *bind_groups),
            Some(&mut *buffer_store),
            Some(&mut *texture_store),
            Some(&mut *pipelines),
        );
    }
    if has_retired {
        shaders.drain_retired_textures(&mut texture_store);
    }
    for handle in dropped_buffers {
        compute_buffers.destroy_with_gpu_buffer(handle, &mut buffer_store);
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

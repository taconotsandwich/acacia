use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::system::param::Res;
use acacia_ecs::system::param::ResMut;
use acacia_ecs::{Phase, World};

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
#[cfg(feature = "compute")]
use crate::readback::{BufferReadbackQueue, execute_buffer_readbacks};
use crate::readback::{ReadbackRegistry, TextureReadbackQueue, execute_texture_readbacks};
use crate::runtime_info::GraphicsRuntimeInfo;
use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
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
        app.add_resource(RuntimeRenderTextureRegistry::with_limits(limits));
        app.add_resource(TextureReadbackQueue::new());
        app.add_system(Phase::PreRender, texture_pool_evict_system);
        app.add_system(Phase::PreRender, buffer_pool_evict_system);
        app.schedule
            .add_system_to_set(Phase::Render, "FlushFrameUploads", flush_frame_uploads_system);
        app.schedule
            .add_frame_end_system_to_set("TextureReadback", execute_texture_readbacks_system);
        app.schedule
            .add_frame_end_system_to_set("TextureRelease", drain_dropped_textures_system);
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
                && app.world.get_resource::<RuntimeRenderTextureRegistry>().is_some()
                && app.world.get_resource::<PipelineCache>().is_some(),
            "GpuComputePlugin requires the stores installed by GpuPlugin"
        );
        assert!(
            app.world.get_resource::<ComputeShaderRegistry>().is_none()
                && app.world.get_resource::<ComputeBufferRegistry>().is_none()
                && app.world.get_resource::<ComputeDispatchQueue>().is_none()
                && app.world.get_resource::<BufferReadbackQueue>().is_none(),
            "GpuComputePlugin was installed more than once"
        );

        app.add_resource(ComputeShaderRegistry::new());
        app.add_resource(ComputeBufferRegistry::new());
        app.add_resource(ComputeDispatchQueue::new());
        app.add_resource(BufferReadbackQueue::new());
        // Screen capture shares the registry, so rendering may have
        // installed it already.
        if app.world.get_resource::<ReadbackRegistry>().is_none() {
            app.add_resource(ReadbackRegistry::new());
        }
        app.schedule
            .add_system_to_set(Phase::PreRender, "ComputeDispatch", compute_dispatch_system);
        app.schedule
            .configure_set_order(Phase::PreRender, "ComputeDispatch", "FrustumCull");
        app.schedule
            .add_frame_end_system_to_set("BufferReadback", execute_buffer_readbacks_system);
        app.schedule
            .add_frame_end_system_to_set("ComputeRelease", drain_dropped_compute_objects_system);
        app.schedule
            .configure_set_order(Phase::PostRender, "BufferReadback", "ComputeRelease");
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

/// Submit queued render texture readbacks before dropped textures are
/// released. Runs in `Phase::PostRender` on rendered frames and at frame end
/// on unrendered frames, skipping mutable borrows when idle.
fn execute_texture_readbacks_system(world: &mut World) {
    if world
        .get_resource::<TextureReadbackQueue>()
        .as_deref()
        .is_none_or(TextureReadbackQueue::is_empty)
    {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    world.resource_scope::<TextureReadbackQueue, _>(|world, mut queue| {
        world.resource_scope::<RuntimeRenderTextureRegistry, _>(|world, mut runtime_render_textures| {
            world.resource_scope::<TextureStore, _>(|world, mut textures| {
                let mut readbacks = world.get_resource_mut::<ReadbackRegistry>();
                execute_texture_readbacks(
                    &mut queue,
                    &mut runtime_render_textures,
                    readbacks.as_deref_mut(),
                    &gpu,
                    &mut textures,
                );
            });
        });
    });
}

/// Submit queued compute buffer readbacks after dispatches and rendering,
/// before dropped compute objects are released. Runs in `Phase::PostRender` on
/// rendered frames and at frame end on unrendered frames, skipping mutable
/// borrows when idle.
#[cfg(feature = "compute")]
fn execute_buffer_readbacks_system(world: &mut World) {
    if world
        .get_resource::<BufferReadbackQueue>()
        .as_deref()
        .is_none_or(BufferReadbackQueue::is_empty)
    {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    world.resource_scope::<BufferReadbackQueue, _>(|world, mut queue| {
        world.resource_scope::<ComputeBufferRegistry, _>(|world, mut compute_buffers| {
            world.resource_scope::<BufferStore, _>(|world, mut buffers| {
                let mut readbacks = world.get_resource_mut::<ReadbackRegistry>();
                execute_buffer_readbacks(
                    &mut queue,
                    &mut compute_buffers,
                    readbacks.as_deref_mut(),
                    &gpu,
                    &mut buffers,
                );
            });
        });
    });
}

/// Destroy the runtime and render textures whose owners dropped them since
/// the last frame, at frame end after readbacks submit. Safe in headless
/// worlds without a [`TextureStore`], and avoids marking resources changed on
/// idle frames.
pub fn drain_dropped_textures_system(world: &mut World) {
    let dropped_runtime = world
        .get_resource::<RuntimeTextureRegistry>()
        .map_or_else(Vec::new, |reg| reg.dropped_handles().take());
    if !dropped_runtime.is_empty() {
        let live: Vec<_> = world
            .get_resource::<RuntimeTextureRegistry>()
            .map(|reg| {
                dropped_runtime
                    .into_iter()
                    .filter(|&handle| reg.get(handle).is_some())
                    .collect()
            })
            .unwrap_or_default();
        if !live.is_empty() {
            let has_store = world.get_resource::<TextureStore>().is_some();
            let mut gpu_textures = Vec::new();
            if let Some(mut runtime_textures) = world.get_resource_mut::<RuntimeTextureRegistry>() {
                for handle in live {
                    if !has_store {
                        runtime_textures.destroy(handle);
                    } else if let Some(Some(gpu_texture)) = runtime_textures.remove_entry(handle) {
                        gpu_textures.push(gpu_texture);
                    }
                }
            }
            if !gpu_textures.is_empty()
                && let Some(mut store) = world.get_resource_mut::<TextureStore>()
            {
                for gpu_texture in gpu_textures {
                    let _ = store.destroy(gpu_texture);
                }
            }
        }
    }

    let dropped_render = world
        .get_resource::<RuntimeRenderTextureRegistry>()
        .map_or_else(Vec::new, |reg| reg.dropped_handles().take());
    if !dropped_render.is_empty() {
        let live: Vec<_> = world
            .get_resource::<RuntimeRenderTextureRegistry>()
            .map(|reg| {
                dropped_render
                    .into_iter()
                    .filter(|&handle| reg.get(handle).is_some())
                    .collect()
            })
            .unwrap_or_default();
        if !live.is_empty() {
            let has_store = world.get_resource::<TextureStore>().is_some();
            let mut gpu_textures = Vec::new();
            if let Some(mut runtime_render_textures) = world.get_resource_mut::<RuntimeRenderTextureRegistry>() {
                for handle in live {
                    if !has_store {
                        runtime_render_textures.destroy(handle);
                    } else if let Some(removed) = runtime_render_textures.remove_entry(handle) {
                        gpu_textures.extend(removed.into_iter().flatten());
                    }
                }
            }
            if !gpu_textures.is_empty()
                && let Some(mut store) = world.get_resource_mut::<TextureStore>()
            {
                for gpu_texture in gpu_textures {
                    let _ = store.destroy(gpu_texture);
                }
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
    ResMut<'w, RuntimeRenderTextureRegistry>,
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
        runtime_render_textures,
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
    let mut runtime_render_textures = runtime_render_textures;
    let mut pipeline_cache = pipeline_cache;
    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &shader_modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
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
fn optional_resource_scope<R: acacia_ecs::Resource, T>(
    world: &mut World,
    run: impl FnOnce(&mut World, Option<acacia_ecs::MutRef<'_, R>>) -> T,
) -> T {
    let mut run = Some(run);
    if let Some(value) = world.resource_scope::<R, _>(|world, res| (run.take().unwrap())(world, Some(res))) {
        value
    } else {
        (run.take().unwrap())(world, None)
    }
}

/// Destroy the compute shaders, buffers, readbacks and replaced asset textures
/// whose owners dropped or replaced them since the last frame, at frame end
/// after readbacks submit. Safe in headless worlds without GPU stores, and
/// avoids marking resources changed on idle frames.
#[cfg(feature = "compute")]
pub fn drain_dropped_compute_objects_system(world: &mut World) {
    let dropped_shaders = world
        .get_resource::<ComputeShaderRegistry>()
        .map_or_else(Vec::new, |reg| reg.dropped_handles().take());
    let live_shaders: Vec<_> = world
        .get_resource::<ComputeShaderRegistry>()
        .map(|reg| {
            dropped_shaders
                .into_iter()
                .filter(|&handle| reg.get(handle).is_some())
                .collect()
        })
        .unwrap_or_default();
    let has_retired = world
        .get_resource::<ComputeShaderRegistry>()
        .as_deref()
        .is_some_and(ComputeShaderRegistry::has_retired_textures);
    if !live_shaders.is_empty() || has_retired {
        world.resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            if !live_shaders.is_empty() {
                optional_resource_scope::<ShaderModuleStore, _>(world, |world, mut shader_modules| {
                    optional_resource_scope::<BindGroupStore, _>(world, |world, mut bind_groups| {
                        optional_resource_scope::<BufferStore, _>(world, |world, mut buffer_store| {
                            optional_resource_scope::<TextureStore, _>(world, |world, mut texture_store| {
                                optional_resource_scope::<PipelineCache, _>(world, |_world, mut pipelines| {
                                    for handle in live_shaders {
                                        let Some(entry) = shaders.get(handle) else {
                                            continue;
                                        };
                                        let has_module = entry.module.is_some();
                                        let has_uniform_buffer = entry.uniform_buffer.is_some();
                                        let has_bind_group_layout =
                                            entry.kernels.iter().any(|kernel| kernel.bind_group_layout.is_some());
                                        let has_owned_textures = entry
                                            .texture_bindings
                                            .values()
                                            .any(|binding| binding.owns_resolved && binding.resolved.is_some());
                                        shaders.destroy_with_optional_gpu_resources(
                                            handle,
                                            if has_module {
                                                shader_modules.as_deref_mut()
                                            } else {
                                                None
                                            },
                                            if has_bind_group_layout {
                                                bind_groups.as_deref_mut()
                                            } else {
                                                None
                                            },
                                            if has_uniform_buffer {
                                                buffer_store.as_deref_mut()
                                            } else {
                                                None
                                            },
                                            if has_owned_textures {
                                                texture_store.as_deref_mut()
                                            } else {
                                                None
                                            },
                                            if has_module { pipelines.as_deref_mut() } else { None },
                                        );
                                    }
                                });
                            });
                        });
                    });
                });
            }
            if shaders.has_retired_textures()
                && let Some(mut texture_store) = world.get_resource_mut::<TextureStore>()
            {
                shaders.drain_retired_textures(&mut texture_store);
            }
        });
    }

    let dropped_buffers = world
        .get_resource::<ComputeBufferRegistry>()
        .map_or_else(Vec::new, |reg| reg.dropped_handles().take());
    if !dropped_buffers.is_empty() {
        let live: Vec<_> = world
            .get_resource::<ComputeBufferRegistry>()
            .map(|reg| {
                dropped_buffers
                    .into_iter()
                    .filter(|&handle| reg.get(handle).is_some())
                    .collect()
            })
            .unwrap_or_default();
        if !live.is_empty() {
            world.resource_scope::<ComputeBufferRegistry, _>(|world, mut compute_buffers| {
                if let Some(mut buffer_store) = world.get_resource_mut::<BufferStore>() {
                    for handle in live {
                        compute_buffers.destroy_with_gpu_buffer(handle, &mut buffer_store);
                    }
                } else {
                    for handle in live {
                        compute_buffers.destroy(handle);
                    }
                }
            });
        }
    }

    let has_dropped_readbacks = world
        .get_resource::<ReadbackRegistry>()
        .is_some_and(|reg| !reg.dropped_handles().is_empty());
    if has_dropped_readbacks && let Some(mut readbacks) = world.get_resource_mut::<ReadbackRegistry>() {
        readbacks.drain_dropped();
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

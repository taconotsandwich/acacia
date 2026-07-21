use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::Phase;

use crate::bind_group_store::BindGroupStore;
use crate::blit_queue::BlitQueue;
use crate::buffer_pool::BufferPool;
use crate::buffer_store::BufferStore;
use crate::compute_buffer::ComputeBufferRegistry;
use crate::compute_shader::{
    execute_compute_dispatches, ComputeDispatchContext, ComputeDispatchQueue, ComputeShaderRegistry,
};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::pipeline_cache::PipelineCache;
use crate::readback::ReadbackRegistry;
use crate::render_texture::RenderTextureRegistry;
use crate::runtime_texture::Tex2DRegistry;
use crate::sampler_cache::SamplerCache;
use crate::shader_module_store::ShaderModuleStore;
use crate::texture_pool::TexturePool;
use crate::texture_store::TextureStore;
use crate::GraphicsConfig;

pub struct GpuPlugin;

impl GpuPlugin {
    /// Initialize GPU resources and return an error instead of panicking when
    /// no suitable adapter/device is available.
    pub fn try_build(app: &mut App) -> Result<(), GpuError> {
        if app.world.get_resource::<GpuDevice>().is_some() {
            return Ok(());
        }
        let gpu = match app.world.get_resource::<GraphicsConfig>().cloned() {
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
        app.add_resource(gpu);
        Self::insert_gpu_stores(app);
    }

    fn insert_gpu_stores(app: &mut App) {
        app.add_resource(BufferStore::new());
        app.add_resource(BufferPool::new());
        app.add_resource(TextureStore::new());
        app.add_resource(TexturePool::new());
        app.add_resource(SamplerCache::new());
        app.add_resource(ShaderModuleStore::new());
        app.add_resource(BindGroupStore::new());
        app.add_resource(PipelineCache::new());
        app.add_resource(ComputeShaderRegistry::new());
        app.add_resource(ComputeBufferRegistry::new());
        app.add_resource(Tex2DRegistry::new());
        app.add_resource(RenderTextureRegistry::new());
        app.add_resource(ReadbackRegistry::new());
        app.add_resource(ComputeDispatchQueue::new());
        app.add_resource(BlitQueue::new());

        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ComputeDispatch",
            compute_dispatch_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "ComputeDispatch", "FrustumCull");
        app.add_system(Phase::PreRender, texture_pool_evict_system);
        app.add_system(Phase::PreRender, buffer_pool_evict_system);
    }
}

impl Plugin for GpuPlugin {
    fn build(&self, app: &mut App) {
        if let Err(err) = Self::try_build(app) {
            tracing::warn!("GPU plugin disabled: {err}");
        }
    }
}

fn texture_pool_evict_system(mut pool: ResMut<TexturePool>, mut textures: ResMut<TextureStore>) {
    pool.evict_stale(&mut textures, 3);
}

fn buffer_pool_evict_system(mut pool: ResMut<BufferPool>, mut buffers: ResMut<BufferStore>) {
    pool.evict_stale(&mut buffers, 3);
}

type ComputeDispatchSystemParams<'w> = (
    Option<Res<'w, GpuDevice>>,
    Option<Res<'w, ShaderModuleStore>>,
    Option<Res<'w, SamplerCache>>,
    Option<ResMut<'w, ComputeDispatchQueue>>,
    Option<ResMut<'w, ComputeShaderRegistry>>,
    Option<ResMut<'w, ComputeBufferRegistry>>,
    Option<ResMut<'w, BindGroupStore>>,
    Option<ResMut<'w, BufferStore>>,
    Option<ResMut<'w, TextureStore>>,
    Option<ResMut<'w, Tex2DRegistry>>,
    Option<ResMut<'w, PipelineCache>>,
);

fn compute_dispatch_system(params: ComputeDispatchSystemParams<'_>) {
    let (
        Some(gpu),
        Some(shader_modules),
        Some(sampler_cache),
        Some(queue),
        Some(shaders),
        Some(compute_buffers),
        Some(bind_groups),
        Some(buffer_store),
        Some(texture_store),
        Some(runtime_textures),
        Some(pipeline_cache),
    ) = params
    else {
        return;
    };
    let mut queue = queue;
    let mut shaders = shaders;
    let mut compute_buffers = compute_buffers;
    let mut bind_groups = bind_groups;
    let mut buffer_store = buffer_store;
    let mut texture_store = texture_store;
    let mut runtime_textures = runtime_textures;
    let mut pipeline_cache = pipeline_cache;
    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &shader_modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };

    if let Err(err) =
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
    {
        tracing::warn!("compute dispatch failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn plugin_inserts_all_resources() {
        if try_init_gpu().is_none() {
            return;
        };
        let mut app = App::new();
        GpuPlugin::try_build(&mut app).expect("gpu should initialize");

        app.world.resource::<GpuDevice>();
        app.world.resource::<BufferStore>();
        app.world.resource::<BufferPool>();
        app.world.resource::<TextureStore>();
        app.world.resource::<TexturePool>();
        app.world.resource::<SamplerCache>();
        app.world.resource::<ShaderModuleStore>();
        app.world.resource::<BindGroupStore>();
        app.world.resource::<PipelineCache>();
        app.world.resource::<ComputeShaderRegistry>();
        app.world.resource::<ComputeBufferRegistry>();
        app.world.resource::<Tex2DRegistry>();
        app.world.resource::<RenderTextureRegistry>();
        app.world.resource::<ReadbackRegistry>();
        app.world.resource::<ComputeDispatchQueue>();
        app.world.resource::<BlitQueue>();
    }

    #[test]
    fn evict_system_runs_without_panic() {
        if try_init_gpu().is_none() {
            return;
        };
        let mut app = App::new();
        GpuPlugin::try_build(&mut app).expect("gpu should initialize");
        app.update();
    }

    #[test]
    fn try_build_reports_failure_or_inserts_resources() {
        let mut app = App::new();
        match GpuPlugin::try_build(&mut app) {
            Ok(()) => {
                app.world.resource::<GpuDevice>();
                app.world.resource::<BufferStore>();
            }
            Err(_err) => {
                assert!(app.world.get_resource::<GpuDevice>().is_none());
                assert!(app.world.get_resource::<BufferStore>().is_none());
            }
        }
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
        app.world.resource::<TextureStore>();
        app.world.resource::<BufferStore>();
    }

    #[test]
    fn plugin_build_does_not_panic_when_gpu_is_unavailable() {
        let mut app = App::new();
        app.add_plugin(GpuPlugin);

        if app.world.get_resource::<GpuDevice>().is_some() {
            app.world.resource::<BufferStore>();
        } else {
            assert!(app.world.get_resource::<BufferStore>().is_none());
        }
    }
}

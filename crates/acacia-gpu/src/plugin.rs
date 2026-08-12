use acacia_app::app::App;
use acacia_app::plugin::Plugin;
#[cfg(feature = "compute")]
use acacia_ecs::system::param::Res;
use acacia_ecs::system::param::ResMut;
use acacia_ecs::Phase;

use crate::bind_group_store::BindGroupStore;
use crate::buffer_pool::BufferPool;
use crate::buffer_store::BufferStore;
#[cfg(feature = "compute")]
use crate::compute_buffer::ComputeBufferRegistry;
#[cfg(feature = "compute")]
use crate::compute_shader::{
    execute_compute_dispatches, ComputeDispatchContext, ComputeDispatchQueue, ComputeShaderRegistry,
};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::pipeline_cache::PipelineCache;
#[cfg(feature = "compute")]
use crate::readback::ReadbackRegistry;
use crate::render_texture::RenderTextureRegistry;
use crate::runtime_info::GraphicsRuntimeInfo;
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
        app.add_resource(GraphicsRuntimeInfo::from_device(&gpu));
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
        app.add_resource(Tex2DRegistry::new());
        app.add_resource(RenderTextureRegistry::new());
        app.add_system(Phase::PreRender, texture_pool_evict_system);
        app.add_system(Phase::PreRender, buffer_pool_evict_system);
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
                && app.world.get_resource::<Tex2DRegistry>().is_some()
                && app.world.get_resource::<PipelineCache>().is_some(),
            "GpuComputePlugin requires the stores installed by GpuPlugin"
        );
        assert!(
            app.world.get_resource::<ComputeShaderRegistry>().is_none()
                && app.world.get_resource::<ComputeBufferRegistry>().is_none()
                && app.world.get_resource::<ComputeDispatchQueue>().is_none()
                && app.world.get_resource::<ReadbackRegistry>().is_none(),
            "GpuComputePlugin was installed more than once"
        );

        app.add_resource(ComputeShaderRegistry::new());
        app.add_resource(ComputeBufferRegistry::new());
        app.add_resource(ComputeDispatchQueue::new());
        app.add_resource(ReadbackRegistry::new());
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "ComputeDispatch",
            compute_dispatch_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "ComputeDispatch", "FrustumCull");
    }
}

impl Plugin for GpuPlugin {
    fn build(&self, app: &mut App) {
        Self::try_build(app)
            .unwrap_or_else(|error| panic!("GPU plugin initialization failed: {error}"));
    }
}

fn texture_pool_evict_system(mut pool: ResMut<TexturePool>, mut textures: ResMut<TextureStore>) {
    pool.evict_stale(&mut textures, 3);
}

fn buffer_pool_evict_system(mut pool: ResMut<BufferPool>, mut buffers: ResMut<BufferStore>) {
    pool.evict_stale(&mut buffers, 3);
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
    ResMut<'w, Tex2DRegistry>,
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
        pipeline_cache,
    ) = params;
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

    execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
        .unwrap_or_else(|error| panic!("compute dispatch failed: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{gpu_test_graphics_config, try_init_gpu};

    #[test]
    fn plugin_inserts_only_rendering_resources() {
        if try_init_gpu().is_none() {
            return;
        };
        let mut app = App::new();
        app.add_resource(gpu_test_graphics_config());
        GpuPlugin::try_build(&mut app).expect("gpu should initialize");

        app.world.resource::<GpuDevice>();
        app.world.resource::<GraphicsRuntimeInfo>();
        app.world.resource::<BufferStore>();
        app.world.resource::<BufferPool>();
        app.world.resource::<TextureStore>();
        app.world.resource::<TexturePool>();
        app.world.resource::<SamplerCache>();
        app.world.resource::<ShaderModuleStore>();
        app.world.resource::<BindGroupStore>();
        app.world.resource::<PipelineCache>();
        app.world.resource::<Tex2DRegistry>();
        app.world.resource::<RenderTextureRegistry>();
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

        app.world.resource::<ComputeShaderRegistry>();
        app.world.resource::<ComputeBufferRegistry>();
        app.world.resource::<ComputeDispatchQueue>();
        app.world.resource::<ReadbackRegistry>();
        app.update();
    }

    #[test]
    fn evict_system_runs_without_panic() {
        if try_init_gpu().is_none() {
            return;
        };
        let mut app = App::new();
        app.add_resource(gpu_test_graphics_config());
        GpuPlugin::try_build(&mut app).expect("gpu should initialize");
        app.update();
    }

    #[test]
    fn try_build_reports_failure_or_inserts_resources() {
        if try_init_gpu().is_none() {
            return;
        }
        let mut app = App::new();
        app.add_resource(gpu_test_graphics_config());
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
        assert_eq!(
            app.world.resource::<GraphicsRuntimeInfo>().adapter(),
            gpu.adapter_info()
        );
        app.world.resource::<TextureStore>();
        app.world.resource::<BufferStore>();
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
}

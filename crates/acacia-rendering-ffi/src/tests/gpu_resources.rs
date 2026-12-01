use super::{GpuResourcesMask, RemovedGpuResources};
use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, PipelineCache, SamplerCache, ShaderModuleStore, TextureStore};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[test]
fn checked_out_resources_restore_on_panic() {
    let mut world = World::new();
    world.insert_resource(TextureStore::new());
    world.insert_resource(BufferStore::new());
    world.insert_resource(BindGroupStore::new());
    world.insert_resource(SamplerCache::new());
    world.insert_resource(ShaderModuleStore::new());
    world.insert_resource(PipelineCache::new());

    let result = catch_unwind(AssertUnwindSafe(|| {
        let guard = RemovedGpuResources::take(
            &mut world,
            GpuResourcesMask::new()
                .with_textures(true)
                .with_buffers(true)
                .with_bind_groups(true)
                .with_samplers(true)
                .with_shader_modules(true)
                .with_pipelines(true),
        );
        assert!(guard.textures.is_some());
        assert!(guard.buffers.is_some());
        assert!(guard.world.get_resource::<TextureStore>().is_none());
        panic!("simulated GPU pipeline panic");
    }));

    assert!(result.is_err());
    assert!(world.get_resource::<TextureStore>().is_some());
    assert!(world.get_resource::<BufferStore>().is_some());
    assert!(world.get_resource::<BindGroupStore>().is_some());
    assert!(world.get_resource::<SamplerCache>().is_some());
    assert!(world.get_resource::<ShaderModuleStore>().is_some());
    assert!(world.get_resource::<PipelineCache>().is_some());
}

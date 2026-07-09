use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureStore};

pub(crate) struct RemovedTextureGpuResources {
    world: *mut World,
    pub(crate) gpu: Option<GpuDevice>,
    pub(crate) texture_store: Option<TextureStore>,
}

impl RemovedTextureGpuResources {
    pub(crate) fn take(world: &mut World, include_gpu: bool) -> Self {
        let gpu = if include_gpu {
            world.remove_resource::<GpuDevice>()
        } else {
            None
        };
        let texture_store = world.remove_resource::<TextureStore>();
        Self {
            world,
            gpu,
            texture_store,
        }
    }
}

impl Drop for RemovedTextureGpuResources {
    fn drop(&mut self) {
        // SAFETY: created from the unique `&mut World` supplied by the FFI
        // world callback and dropped before that callback returns.
        let world = unsafe { &mut *self.world };
        if let Some(gpu) = self.gpu.take() {
            world.insert_resource(gpu);
        }
        if let Some(texture_store) = self.texture_store.take() {
            world.insert_resource(texture_store);
        }
    }
}

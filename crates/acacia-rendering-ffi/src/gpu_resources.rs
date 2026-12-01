//! Panic-safe RAII checkout for GPU world resources removed temporarily while
//! other registries mutably borrow `&mut World`.

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, ShaderModuleStore, TextureStore,
};

/// Selection mask of GPU resources to check out from [`World`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GpuResourcesMask {
    pub gpu: bool,
    pub textures: bool,
    pub buffers: bool,
    pub bind_groups: bool,
    pub samplers: bool,
    pub shader_modules: bool,
    pub pipelines: bool,
}

impl GpuResourcesMask {
    /// Returns an empty resource selection.
    pub const fn new() -> Self {
        Self {
            gpu: false,
            textures: false,
            buffers: false,
            bind_groups: false,
            samplers: false,
            shader_modules: false,
            pipelines: false,
        }
    }

    pub const fn with_gpu(mut self, include: bool) -> Self {
        self.gpu = include;
        self
    }

    pub const fn with_textures(mut self, include: bool) -> Self {
        self.textures = include;
        self
    }

    pub const fn with_buffers(mut self, include: bool) -> Self {
        self.buffers = include;
        self
    }

    pub const fn with_bind_groups(mut self, include: bool) -> Self {
        self.bind_groups = include;
        self
    }

    pub const fn with_samplers(mut self, include: bool) -> Self {
        self.samplers = include;
        self
    }

    pub const fn with_shader_modules(mut self, include: bool) -> Self {
        self.shader_modules = include;
        self
    }

    pub const fn with_pipelines(mut self, include: bool) -> Self {
        self.pipelines = include;
        self
    }
}

/// Checked-out GPU resources restored automatically into `world` on drop.
pub struct RemovedGpuResources<'w> {
    pub world: &'w mut World,
    pub gpu: Option<GpuDevice>,
    pub textures: Option<TextureStore>,
    pub buffers: Option<BufferStore>,
    pub bind_groups: Option<BindGroupStore>,
    pub samplers: Option<SamplerCache>,
    pub shader_modules: Option<ShaderModuleStore>,
    pub pipelines: Option<PipelineCache>,
}

impl<'w> RemovedGpuResources<'w> {
    /// Removes the requested GPU resources from `world` and restores them when
    /// dropped, even if intermediate work panics.
    pub fn take(world: &'w mut World, mask: GpuResourcesMask) -> Self {
        let gpu = mask.gpu.then(|| world.remove_resource::<GpuDevice>()).flatten();
        let textures = mask.textures.then(|| world.remove_resource::<TextureStore>()).flatten();
        let buffers = mask.buffers.then(|| world.remove_resource::<BufferStore>()).flatten();
        let bind_groups = mask
            .bind_groups
            .then(|| world.remove_resource::<BindGroupStore>())
            .flatten();
        let samplers = mask.samplers.then(|| world.remove_resource::<SamplerCache>()).flatten();
        let shader_modules = mask
            .shader_modules
            .then(|| world.remove_resource::<ShaderModuleStore>())
            .flatten();
        let pipelines = mask
            .pipelines
            .then(|| world.remove_resource::<PipelineCache>())
            .flatten();
        Self {
            world,
            gpu,
            textures,
            buffers,
            bind_groups,
            samplers,
            shader_modules,
            pipelines,
        }
    }
}

impl Drop for RemovedGpuResources<'_> {
    fn drop(&mut self) {
        let world = &mut *self.world;
        if let Some(gpu) = self.gpu.take() {
            world.insert_resource(gpu);
        }
        if let Some(textures) = self.textures.take() {
            world.insert_resource(textures);
        }
        if let Some(buffers) = self.buffers.take() {
            world.insert_resource(buffers);
        }
        if let Some(bind_groups) = self.bind_groups.take() {
            world.insert_resource(bind_groups);
        }
        if let Some(samplers) = self.samplers.take() {
            world.insert_resource(samplers);
        }
        if let Some(shader_modules) = self.shader_modules.take() {
            world.insert_resource(shader_modules);
        }
        if let Some(pipelines) = self.pipelines.take() {
            world.insert_resource(pipelines);
        }
    }
}

#[cfg(test)]
#[path = "tests/gpu_resources.rs"]
mod tests;

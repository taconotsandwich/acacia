use acacia_rhi::Handle;

pub type GpuBufferId = Handle<crate::api::Buffer>;
pub type GpuTextureId = Handle<crate::texture_store::TextureEntry>;
pub type GpuTextureViewId = Handle<crate::api::TextureView>;
pub type GpuSamplerId = Handle<crate::api::Sampler>;
pub type GpuShaderModuleId = Handle<crate::api::ShaderModule>;
pub type GpuRenderPipelineId = Handle<crate::pipeline_cache::RenderPipelineEntry>;
pub type GpuComputePipelineId = Handle<crate::pipeline_cache::ComputePipelineEntry>;
pub type GpuBindGroupId = Handle<crate::api::BindGroup>;
pub type GpuBindGroupLayoutId = Handle<crate::api::BindGroupLayout>;

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;

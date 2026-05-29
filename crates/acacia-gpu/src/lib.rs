pub mod bind_group_store;
pub mod blit_queue;
pub mod buffer_pool;
pub mod buffer_store;
pub mod compute_buffer;
pub mod compute_shader;
pub mod device;
pub mod error;
pub mod handle;
pub mod pipeline_cache;
pub mod plugin;
pub mod readback;
pub mod render_texture;
pub mod runtime_texture;
pub mod sampler_cache;
pub mod shader_module_store;
pub(crate) mod slot_map;
pub mod surface;
pub(crate) mod test_helpers;
pub mod texture_pool;
pub mod texture_store;
pub mod timestamp_query;

// wgpu spec-level re-exports (stable WebGPU types, not implementation details)
pub use wgpu::BlendState;
pub use wgpu::BufferUsages;
pub use wgpu::ColorTargetState;
pub use wgpu::CompareFunction;
pub use wgpu::DepthStencilState;
pub use wgpu::Extent3d;
pub use wgpu::MultisampleState;
pub use wgpu::PrimitiveState;
pub use wgpu::PrimitiveTopology;
pub use wgpu::SamplerDescriptor;
pub use wgpu::TexelCopyBufferLayout;
pub use wgpu::TextureDimension;
pub use wgpu::TextureFormat;
pub use wgpu::TextureUsages;
pub use wgpu::VertexAttribute;
pub use wgpu::VertexBufferLayout;
pub use wgpu::VertexFormat;
pub use wgpu::VertexStepMode;

pub use bind_group_store::{BindGroupEntry, BindGroupStore};
pub use blit_queue::{BlitQueue, PendingBlit};
pub use buffer_pool::BufferPool;
pub use buffer_store::{BufferDescriptor, BufferStore};
pub use compute_buffer::{
    ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeBufferType,
};
pub use compute_shader::{
    execute_compute_dispatches, ComputeDispatchContext, ComputeDispatchError, ComputeDispatchQueue,
    ComputeKernel, ComputeShaderEntry, ComputeShaderHandle, ComputeShaderRegistry,
    ComputeStorageBufferLayout, ComputeTextureLayout, ComputeTextureSampleType,
    ComputeUniformLayout, ComputeUnsupportedBinding, PendingDispatch,
};
pub use device::{GpuDevice, BINDLESS_TEXTURE_ARRAY_SIZE};
pub use error::GpuError;
pub use handle::{
    BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle, Handle,
    RenderPipelineHandle, SamplerHandle, ShaderModuleHandle, TextureHandle, TextureViewHandle,
};
pub use pipeline_cache::{
    ComputePipelineDescriptor, FragmentState, PipelineCache, RenderPipelineDescriptor, VertexState,
};
pub use plugin::GpuPlugin;
pub use readback::{
    read_texture_rgba8, ReadbackHandle, ReadbackRegistry, ReadbackRequest, ReadbackStatus,
};
pub use render_texture::{
    RenderTexture, RenderTextureFormat, RenderTextureRegistry, RenderTextureTarget,
};
pub use runtime_texture::{
    FilterMode, RuntimeTexture, RuntimeTextureFormat, Tex2DRegistry, TextureWrapMode,
};
pub use sampler_cache::SamplerCache;
pub use shader_module_store::ShaderModuleStore;
pub use surface::Surface;
pub use texture_pool::TexturePool;
pub use texture_store::{TextureDescriptor, TextureStore};
pub use timestamp_query::TimestampQueryPool;

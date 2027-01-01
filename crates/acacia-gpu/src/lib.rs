pub mod adapter;
pub mod api;
pub mod bind_group_store;
pub mod buffer_pool;
pub mod buffer_store;
#[cfg(feature = "compute")]
pub mod compute_buffer;
mod compute_handle;
#[cfg(feature = "compute")]
pub mod compute_shader;
pub mod device;
pub mod dropped_handles;
pub mod engine;
pub mod error;
pub mod frame_slots;
pub mod frame_upload_batch;
pub mod handle;
pub mod pipeline_cache;
pub mod plugin;
pub mod readback;
mod runtime_info;
pub mod runtime_render_texture;
pub mod runtime_texture;
pub mod sampler_cache;
mod selection;
pub mod shader_module_store;
mod shared_texture;
pub(crate) mod slot_map;
pub mod streamed_buffer;
pub mod surface;
#[doc(hidden)]
pub mod test_helpers;
pub mod texture_exchange;
pub mod texture_format;
pub mod texture_pool;
pub mod texture_store;
pub mod timestamp_query;
pub mod upload_snapshot;

pub use api::{
    PipelineCompilationOptions, ShaderArtifactPackage, ShaderArtifactPackageError, ShaderEntryPoint,
    ShaderModuleDescriptor, ShaderOverride,
};
pub use bind_group_store::{BindGroupStore, CachedBindGroupEntry};
pub use buffer_pool::{BufferAliasScope, BufferPool};
pub use buffer_store::BufferStore;
#[cfg(feature = "compute")]
pub use compute_buffer::{
    ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeDataError, MAX_COMPUTE_BUFFER_BYTES,
};
pub use compute_handle::{ComputeInput, ComputeKernel};
#[cfg(feature = "compute")]
pub use compute_shader::ComputeStorageTextureLayout;
#[cfg(feature = "compute")]
pub use compute_shader::dispatch::{
    ComputeDispatchContext, ComputeDispatchQueue, ComputeDispatchSize, INDIRECT_DISPATCH_ARGS_SIZE, PendingDispatch,
    check_indirect_arguments, execute_compute_dispatches,
};
#[cfg(feature = "compute")]
pub use compute_shader::{
    ComputeDispatchError, ComputeInputError, ComputeKernelDescriptor, ComputeKernelEntry, ComputeQueueError,
    ComputeShaderEntry, ComputeShaderHandle, ComputeShaderMetadata, ComputeShaderPackage, ComputeShaderPackageError,
    ComputeShaderRegistry, ComputeShaderStores, ComputeStorageBufferLayout, ComputeTextureBinding,
    ComputeTextureLayout, ComputeUniformField, ComputeUniformLayout,
};
pub use device::{BINDLESS_TEXTURE_ARRAY_SIZE, GpuDevice, GpuDeviceId};
pub use dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
pub use error::GpuError;
pub use frame_slots::FrameSlots;
pub use frame_upload_batch::FrameUploadBatch;
pub use handle::{
    GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuRenderPipelineId, GpuSamplerId,
    GpuShaderModuleId, GpuTextureId, GpuTextureViewId,
};
pub use pipeline_cache::{
    CachedComputePipelineDesc, CachedFragmentState, CachedRenderPipelineDesc, CachedVertexState, PipelineCache,
};
#[cfg(feature = "compute")]
pub use plugin::GpuComputePlugin;
pub use plugin::GpuPlugin;
#[cfg(feature = "compute")]
pub use readback::{BufferReadbackQueue, PendingBufferReadback, execute_buffer_readbacks};
pub use readback::{
    GpuReadbackRequest, PendingTextureReadback, ReadbackEntry, ReadbackError, ReadbackHandle, ReadbackRegistry,
    ReadbackStatus, TextureReadbackQueue, execute_texture_readbacks, read_exchange_nv12, read_texture_rgba8,
    read_texture_rgba8_into,
};
pub use runtime_info::GraphicsRuntimeInfo;
pub use runtime_render_texture::{
    RuntimeRenderTextureEntry, RuntimeRenderTextureError, RuntimeRenderTextureRegistry, RuntimeRenderTextureTarget,
};
pub use runtime_texture::{
    RuntimeTextureEntry, RuntimeTextureError, RuntimeTextureHandle, RuntimeTextureRegistry, TextureFilterMode,
};
pub use sampler_cache::SamplerCache;
pub use selection::{
    BackendRequirements, GraphicsConfig, LinkedBackend, SelectionAttempt, SelectionDiagnostics, SelectionFailure,
    SelectionOutcome, linked_backend,
};
pub use shader_module_store::ShaderModuleStore;
pub use streamed_buffer::{StreamedBuffer, StreamedBuffers};
pub use surface::{Surface, SurfaceAlpha, SurfaceFrame};
pub use texture_exchange::{
    ExchangeFrame, ExchangeSlot, ExchangeView, MAX_TEXTURE_EXCHANGE_SLOTS, TextureConsumer, TextureExchangeDescriptor,
    TextureProducer, texture_exchange, texture_exchange_over,
};
pub use texture_format::TextureFormat;
pub use texture_pool::{TextureAliasScope, TexturePool};
pub use texture_store::TextureStore;
pub use timestamp_query::TimestampQueryPool;
pub use upload_snapshot::{UploadSnapshot, grow_capacity_pow2};

pub mod script;

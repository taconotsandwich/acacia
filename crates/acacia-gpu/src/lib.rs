pub mod adapter;
pub mod api;
pub mod bind_group_store;
pub mod buffer_pool;
pub mod buffer_store;
#[cfg(feature = "compute")]
pub mod compute_buffer;
#[cfg(feature = "compute")]
pub mod compute_shader;
pub mod device;
pub mod error;
pub mod frame_slots;
pub mod frame_upload_batch;
pub mod handle;
pub mod pipeline_cache;
pub mod plugin;
pub mod readback;
pub mod render_texture;
mod runtime_info;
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
pub mod texture_pool;
pub mod texture_store;
pub mod timestamp_query;

#[cfg(target_os = "macos")]
pub use acacia_rhi::MachSendRight;
pub use acacia_rhi::{
    AdapterInfo, AdapterSelection, AddressSpace, BackendId, DeviceClass, DevicePreference, Fact,
    FactQuality, GraphicsCapabilities, MemoryHeapInfo, MemoryPropertyFlags, PhysicalDeviceId,
    PowerClass, QueueCapabilities, QueueInfo, SharedMemoryHandle, SharedTextureMemory,
    SoftwareAdapterPolicy, SubmissionId, SurfaceIssue, TimestampResults, TransferStatistics,
    VideoDecodeProfile,
};

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    all(
        any(target_os = "macos", target_os = "windows", target_os = "linux"),
        feature = "wgpu-alternative"
    )
))]
pub use acacia_rhi_wgpu::VulkanInterop;
pub use api::{
    AddressMode, AstcBlock, AstcChannel, BlendComponent, BlendFactor, BlendOperation, BlendState,
    BufferUsages, Color, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState,
    DepthStencilState, Extent3d, Face, FilterMode as GpuFilterMode, FrontFace, GraphicsFeatures,
    GraphicsLimits, IndexFormat, LoadOp, MemoryIntent, MipmapFilterMode, MultisampleState,
    Operations, Origin3d, PrimitiveState, PrimitiveTopology, SamplerBorderColor, SamplerDescriptor,
    ShaderArtifactPackage, ShaderEntryPoint, ShaderOverride, ShaderStage, ShaderStages,
    StencilFaceState, StencilOperation, StencilState, StorageTextureAccess, StoreOp,
    TexelCopyBufferLayout, TextureAspect, TextureDimension, TextureFormat, TextureFormatFeatures,
    TextureSampleType, TextureUsages, TextureViewDimension, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexStepMode, COPY_BYTES_PER_ROW_ALIGNMENT,
};
pub use bind_group_store::{BindGroupEntry, BindGroupStore};
pub use buffer_pool::BufferPool;
pub use buffer_store::{BufferDescriptor, BufferStore};
#[cfg(feature = "compute")]
pub use compute_buffer::{
    ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeBufferType,
};
#[cfg(feature = "compute")]
pub use compute_shader::{
    execute_compute_dispatches, ComputeDispatchContext, ComputeDispatchError, ComputeDispatchQueue,
    ComputeKernel, ComputeKernelDescriptor, ComputeShaderEntry, ComputeShaderHandle,
    ComputeShaderPackage, ComputeShaderPackageError, ComputeShaderRegistry,
    ComputeStorageBufferLayout, ComputeTextureLayout, ComputeTextureSampleType,
    ComputeUniformField, ComputeUniformLayout, PendingDispatch,
};
pub use device::{GpuDevice, GpuDeviceId, BINDLESS_TEXTURE_ARRAY_SIZE};
pub use error::GpuError;
pub use frame_slots::FrameSlots;
pub use frame_upload_batch::FrameUploadBatch;
pub use handle::{
    BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle, Handle,
    RenderPipelineHandle, SamplerHandle, ShaderModuleHandle, TextureHandle, TextureViewHandle,
};
pub use pipeline_cache::{
    ComputePipelineDescriptor, FragmentState, PipelineCache, RenderPipelineDescriptor, VertexState,
};
#[cfg(feature = "compute")]
pub use plugin::GpuComputePlugin;
pub use plugin::GpuPlugin;
pub use readback::{read_texture_rgba8, read_texture_rgba8_into};
#[cfg(feature = "compute")]
pub use readback::{ReadbackHandle, ReadbackRegistry, ReadbackRequest, ReadbackStatus};
pub use render_texture::{
    RenderTexture, RenderTextureFormat, RenderTextureRegistry, RenderTextureTarget,
};
pub use runtime_info::GraphicsRuntimeInfo;
pub use runtime_texture::{
    FilterMode, RuntimeTexture, RuntimeTextureFormat, Tex2DRegistry, TextureWrapMode,
};
pub use sampler_cache::SamplerCache;
pub use selection::{
    linked_backend, BackendRequirements, GraphicsBackendPreference, GraphicsConfig, LinkedBackend,
    SelectionAttempt, SelectionDiagnostics, SelectionFailure, SelectionOutcome,
};
pub use shader_module_store::ShaderModuleStore;
pub use streamed_buffer::{StreamedBuffer, StreamedBuffers};
pub use surface::{Surface, SurfaceAlpha, SurfaceFrame};
pub use texture_exchange::{
    texture_exchange, texture_exchange_over, ExchangeFrame, ExchangeSlot, TextureConsumer,
    TextureExchangeDescriptor, TextureProducer, MAX_TEXTURE_EXCHANGE_SLOTS,
};
pub use texture_pool::TexturePool;
pub use texture_store::{TextureDescriptor, TextureStore};
pub use timestamp_query::TimestampQueryPool;

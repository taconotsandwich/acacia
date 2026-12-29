//! Backend-neutral graphics contracts owned by Acacia.
//!
//! This crate deliberately contains no ECS, application, asset-loader, window,
//! shader-compiler, or native graphics API integration. `acacia-gpu` builds
//! engine services on these values, while backend crates translate them to a
//! concrete API.

pub mod access;
pub mod adapter;
pub mod backend;
pub mod binding;
pub mod command;
pub mod error;
pub mod handle;
pub mod pipeline;
pub mod requirements;
pub mod resource;
pub mod shader;
pub mod shader_reflection;
pub mod sharing;
pub mod surface;
#[doc(hidden)]
pub mod table;
pub mod timestamps;
pub mod transfers;
#[doc(hidden)]
pub mod validation;

pub use access::{
    AccessPlan, BufferAccess, BufferRange, BufferUse, CommandPosition, CommandSite, DirectWrite, SubmissionCatalog,
    TextureAccess, TextureSubresourceRange, TextureUse, collect_access_plan, take_direct_writes,
};
pub use adapter::{
    AdapterInfo, AdapterSelection, AddressSpace, BackendId, DeviceClass, Fact, FactQuality, GRAPHICS_FEATURE_NAMES,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, MemoryHeapInfo, MemoryPropertyFlags, PhysicalDeviceId,
    PowerClass, QueueCapabilities, QueueInfo, VideoDecodeProfile, first_graphics_feature_name, software_adapter_admits,
};
pub use backend::{
    AdapterRequest, BufferReadback, BufferVisit, DeviceDescriptor, OpenedDevice, PollMode, RhiBackendFactory,
    RhiDevice, RhiFuture, SubmissionId, SubmissionProgress,
};
pub use binding::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLifetime,
    BindingResource, BindingType, BufferBinding, BufferBindingType, SamplerBindingType, ShaderStages,
    StorageTextureAccess, TextureSampleType,
};
pub use command::{
    AttachmentOps, BufferDataLayout, BufferSlice, BufferTextureCopyView, ColorAttachment, CommandPacket,
    ComputeCommand, ComputePassPacket, DepthStencilAttachment, FrameOperation, LoadOp, OrderedSubmission,
    QuerySetDescriptor, QueryType, RenderCommand, RenderPassDescriptor, RenderPassPacket, StoreOp, TextureCopyView,
    TimestampWrites, TransferCommand, TransferPacket,
};
pub use error::{
    CommandValidationError, DescriptorValidationError, RhiError, RhiResult, SurfaceIssue, UsageMismatchError,
};
pub use handle::{
    BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle, Handle, ObjectHandle, ObjectKind,
    QuerySetHandle, RenderPipelineHandle, SamplerHandle, ShaderHandle, SurfaceFrameHandle, SurfaceHandle,
    TextureHandle, TextureViewHandle,
};
pub use pipeline::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, ColorTargetState, ColorWrites, ComputePipelineDescriptor,
    DepthBiasState, DepthStencilState, Face, FragmentState, IndexFormat, MultisampleState, PipelineConstant,
    PipelineConstantType, PipelineConstantValue, PrimitiveState, PrimitiveTopology, RenderPipelineDescriptor,
    StencilFaceState, StencilOperation, StencilState, VertexAttribute, VertexBufferLayout, VertexFormat, VertexState,
    VertexStepMode,
};
pub use requirements::{GraphicsLimitRequirements, GraphicsRequirements, TextureFormatRequirement};
pub use resource::{
    AddressMode, AstcBlock, AstcChannel, BufferDescriptor, BufferUsages, COPY_BUFFER_ALIGNMENT,
    COPY_BYTES_PER_ROW_ALIGNMENT, Color, Extent3d, IMMEDIATE_DATA_ALIGNMENT, INDIRECT_BUFFER_OFFSET_ALIGNMENT,
    MemoryIntent, Origin3d, QUERY_RESOLVE_BUFFER_ALIGNMENT, SamplerBorderColor, SamplerDescriptor, TextureAspect,
    TextureCopySide, TextureDescriptor, TextureDimension, TextureFormat, TextureFormatCapabilities,
    TextureFormatFamily, TextureFormatFeatures, TextureSampleClass, TextureUsages, TextureViewDescriptor,
    TextureViewDimension, VERTEX_BUFFER_OFFSET_ALIGNMENT,
};
pub use shader::{
    ArtifactFormatId, ShaderAbi, ShaderAbiCore, ShaderAbiEntry, ShaderAbiValidationError, ShaderArtifact,
    ShaderDescriptor, ShaderEntryPointId, ShaderStage,
};
pub use shader_reflection::{ShaderBindingArray, ShaderBindingType, ShaderTextureClass};
#[cfg(target_os = "macos")]
pub use sharing::MachSendRight;
pub use sharing::{SharedMemoryHandle, SharedTextureMemory, validate_shared_texture_descriptor};
pub use surface::{
    CompositeAlphaMode, PresentMode, SharedSurfaceTarget, SurfaceCapabilities, SurfaceConfiguration, SurfaceDescriptor,
    SurfaceFrame, SurfaceFrameInfo, WindowSurfaceTarget,
};
pub use timestamps::{TimestampReadback, TimestampResults};
#[doc(hidden)]
pub use transfers::TransferCounters;
pub use transfers::TransferStatistics;

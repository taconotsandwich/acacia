mod binding;
mod command;
mod descriptor;
mod object;
mod pipeline;
mod shader;

pub use acacia_rhi::{
    AddressMode, AstcBlock, AstcChannel, BlendComponent, BlendFactor, BlendOperation, BlendState,
    BufferUsages, Color, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState,
    DepthStencilState, Extent3d, Face, FilterMode, FrontFace, GraphicsFeatures, GraphicsLimits,
    IndexFormat, MemoryIntent, MipmapFilterMode, MultisampleState, Origin3d, PrimitiveState,
    PrimitiveTopology, SamplerBorderColor, ShaderStage, ShaderStages, StencilFaceState,
    StencilOperation, StencilState, StorageTextureAccess, TextureAspect, TextureDimension,
    TextureFormat, TextureFormatFeatures, TextureSampleClass, TextureSampleType, TextureUsages,
    TextureViewDimension, VertexAttribute, VertexFormat, VertexStepMode,
};

pub use binding::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferBinding, BufferBindingType, BufferSize, SamplerBindingType,
};
pub(crate) use command::CommandResources;
pub use command::{
    CommandBuffer, CommandEncoder, CommandEncoderDescriptor, ComputePass, ComputePassDescriptor,
    ComputePassTimestampWrites, LoadOp, Operations, QuerySetDescriptor, QueryType, RenderPass,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    RenderPassTimestampWrites, StoreOp, TexelCopyBufferInfo, TexelCopyBufferLayout,
    TexelCopyTextureInfo,
};
pub use descriptor::{
    BufferDescriptor, BufferInitDescriptor, SamplerDescriptor, TextureDescriptor,
    TextureViewDescriptor,
};
pub(crate) use object::WeakShaderModule;
pub use object::{
    BindGroup, BindGroupLayout, Buffer, BufferSlice, ComputePipeline, PipelineLayout, QuerySet,
    RenderPipeline, Sampler, ShaderModule, Texture, TextureView,
};
pub use pipeline::{
    ComputePipelineDescriptor, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPipelineDescriptor, VertexBufferLayout, VertexState,
};
pub use shader::{ShaderArtifactPackage, ShaderEntryPoint, ShaderModuleDescriptor, ShaderOverride};

pub const COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;

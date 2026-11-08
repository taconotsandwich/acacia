use std::sync::Arc;

use acacia_rhi::{
    BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutHandle, BufferDescriptor,
    BufferHandle, ComputePipelineDescriptor, Extent3d, QuerySetDescriptor,
    RenderPipelineDescriptor, SamplerDescriptor, ShaderAbiEntry, SubmissionId,
    SurfaceConfiguration, SurfaceFrameHandle, SurfaceHandle, TextureAspect, TextureDescriptor,
    TextureDimension, TextureHandle, TextureViewDescriptor, TextureViewDimension,
    validation::{BoundBufferSizes, DynamicBinding, ShaderBindingRequirement},
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLBuffer, MTLComputePipelineState, MTLCounterSampleBuffer, MTLDepthStencilState, MTLLibrary,
    MTLRenderPipelineState, MTLSamplerState, MTLTexture,
};
use objc2_quartz_core::CAMetalDrawable;
use parking_lot::Mutex;

use crate::abi::MetalEntryPointExtension;

#[derive(Clone)]
pub(crate) struct NativeBuffer {
    pub(crate) value: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(crate) descriptor: Arc<BufferDescriptor>,
    /// The latest submission that used this buffer.
    pub(crate) last_submission: Option<SubmissionId>,
}

#[derive(Clone)]
pub(crate) struct NativeTexture {
    pub(crate) value: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) descriptor: Arc<TextureDescriptor>,
    pub(crate) surface_frame: Option<SurfaceFrameHandle>,
}

#[derive(Clone)]
pub(crate) struct NativeTextureView {
    pub(crate) value: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) texture: TextureHandle,
    pub(crate) descriptor: Arc<TextureViewDescriptor>,
    pub(crate) texture_descriptor: Arc<TextureDescriptor>,
    pub(crate) format: acacia_rhi::TextureFormat,
    pub(crate) dimension: TextureViewDimension,
    pub(crate) aspect: TextureAspect,
    pub(crate) base_mip_level: u32,
    pub(crate) mip_level_count: u32,
    pub(crate) base_array_layer: u32,
    pub(crate) array_layer_count: u32,
}

impl NativeTextureView {
    pub(crate) fn extent(&self) -> Extent3d {
        let size = self.texture_descriptor.size;
        Extent3d {
            width: mip_dimension(size.width, self.base_mip_level),
            height: mip_dimension(size.height, self.base_mip_level),
            depth_or_array_layers: if self.texture_descriptor.dimension == TextureDimension::D3 {
                mip_dimension(size.depth_or_array_layers, self.base_mip_level)
            } else {
                self.array_layer_count
            },
        }
    }
}

fn mip_dimension(value: u32, level: u32) -> u32 {
    value.checked_shr(level).unwrap_or(0).max(1)
}

#[derive(Clone)]
pub(crate) struct NativeSampler {
    pub(crate) value: Retained<ProtocolObject<dyn MTLSamplerState>>,
    pub(crate) descriptor: Arc<SamplerDescriptor>,
}

#[derive(Clone)]
pub(crate) struct NativeShader {
    pub(crate) library: Retained<ProtocolObject<dyn MTLLibrary>>,
    pub(crate) entry_points: Arc<[ShaderAbiEntry<MetalEntryPointExtension>]>,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroupLayout {
    pub(crate) descriptor: Arc<BindGroupLayoutDescriptor>,
}

#[derive(Clone)]
pub(crate) enum NativeBindingResource {
    Buffer {
        value: Retained<ProtocolObject<dyn MTLBuffer>>,
        offset: u64,
        size: u64,
    },
    Sampler(Retained<ProtocolObject<dyn MTLSamplerState>>),
    Texture(Retained<ProtocolObject<dyn MTLTexture>>),
}

#[derive(Clone)]
pub(crate) struct NativeBinding {
    pub(crate) binding: u32,
    pub(crate) resource: NativeBindingResource,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroup {
    pub(crate) layout: BindGroupLayoutHandle,
    pub(crate) native_entries: Arc<[NativeBinding]>,
    /// The descriptor's own entries, kept verbatim. Validation never needed them; the access
    /// walk does, because a `BindGroupHandle` alone does not say which textures it names.
    pub(crate) entries: Arc<[BindGroupEntry]>,
    pub(crate) buffers: Vec<BufferHandle>,
    pub(crate) dynamic_bindings: Vec<DynamicBinding>,
    pub(crate) buffer_sizes: Vec<BoundBufferSizes>,
}

#[derive(Clone)]
pub(crate) struct NativeRenderPipeline {
    pub(crate) value: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pub(crate) descriptor: Arc<RenderPipelineDescriptor>,
    pub(crate) binding_requirements: Arc<[ShaderBindingRequirement]>,
    pub(crate) depth_stencil: Option<Retained<ProtocolObject<dyn MTLDepthStencilState>>>,
    pub(crate) vertex_buffer_slots: Arc<[u16]>,
    pub(crate) vertex_abi: ShaderAbiEntry<MetalEntryPointExtension>,
    pub(crate) fragment_abi: Option<ShaderAbiEntry<MetalEntryPointExtension>>,
}

#[derive(Clone)]
pub(crate) struct NativeComputePipeline {
    pub(crate) value: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(crate) descriptor: Arc<ComputePipelineDescriptor>,
    pub(crate) binding_requirements: Arc<[ShaderBindingRequirement]>,
    pub(crate) abi: ShaderAbiEntry<MetalEntryPointExtension>,
}

#[derive(Clone)]
pub(crate) struct NativeQuerySet {
    pub(crate) storage: NativeQueryStorage,
    pub(crate) descriptor: Arc<QuerySetDescriptor>,
}

#[derive(Clone)]
pub(crate) enum NativeQueryStorage {
    Occlusion(NativeBuffer),
    Timestamp(NativeTimestampQueries),
}

#[derive(Clone)]
pub(crate) struct NativeTimestampQueries {
    pub(crate) buffer: Retained<ProtocolObject<dyn MTLCounterSampleBuffer>>,
    pub(crate) last_writes: Arc<Mutex<Vec<Option<SubmissionId>>>>,
}

pub(crate) struct NativeSurface {
    pub(crate) configuration: Mutex<Option<SurfaceConfiguration>>,
    pub(crate) acquisition: crate::acquisition::Acquisition<SurfaceConfiguration, AcquiredDrawable>,
}

pub(crate) struct AcquiredDrawable(pub(crate) Retained<ProtocolObject<dyn CAMetalDrawable>>);
// SAFETY: a drawable moves from the acquisition worker to the encoding thread through the
// mailbox, and the worker never uses a published drawable again, so one thread uses it at a time.
unsafe impl Send for AcquiredDrawable {}

pub(crate) struct NativeSurfaceFrame {
    pub(crate) surface: SurfaceHandle,
    pub(crate) texture: TextureHandle,
    pub(crate) drawable: Retained<ProtocolObject<dyn CAMetalDrawable>>,
    pub(crate) presentation_scheduled: bool,
}

pub(crate) struct DeferredObject {
    pub(crate) retire_after: Option<acacia_rhi::SubmissionId>,
    pub(crate) _resource: DeferredResource,
}

#[allow(dead_code)]
pub(crate) enum DeferredResource {
    Buffer(NativeBuffer),
    Texture(NativeTexture),
    TextureView(NativeTextureView),
    Sampler(NativeSampler),
    Shader(NativeShader),
    RenderPipeline(Box<NativeRenderPipeline>),
    ComputePipeline(Box<NativeComputePipeline>),
    BindGroup(NativeBindGroup),
    BindGroupLayout(NativeBindGroupLayout),
    QuerySet(NativeQuerySet),
    Surface(Arc<NativeSurface>),
}

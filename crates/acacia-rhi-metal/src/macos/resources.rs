use std::sync::Arc;

use acacia_rhi::{
    BindGroupLayoutDescriptor, BufferDescriptor, DepthBiasState, PrimitiveState,
    QuerySetDescriptor, SamplerDescriptor, SurfaceConfiguration, SurfaceFrameHandle, SurfaceHandle,
    TextureAspect, TextureDescriptor, TextureHandle, TextureViewDimension,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLBuffer, MTLComputePipelineState, MTLDepthStencilState, MTLLibrary, MTLRenderPipelineState,
    MTLSamplerState, MTLTexture,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use parking_lot::Mutex;

use crate::MetalEntryPointAbi;

#[derive(Clone)]
pub(crate) struct NativeBuffer {
    pub(crate) value: Retained<ProtocolObject<dyn MTLBuffer>>,
    pub(crate) descriptor: BufferDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeTexture {
    pub(crate) value: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) descriptor: TextureDescriptor,
    pub(crate) surface_frame: Option<SurfaceFrameHandle>,
}

#[derive(Clone)]
pub(crate) struct NativeTextureView {
    pub(crate) value: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) texture: TextureHandle,
    pub(crate) descriptor: TextureDescriptor,
    pub(crate) format: acacia_rhi::TextureFormat,
    pub(crate) dimension: TextureViewDimension,
    pub(crate) aspect: TextureAspect,
    pub(crate) mip_level_count: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone)]
pub(crate) struct NativeSampler {
    pub(crate) value: Retained<ProtocolObject<dyn MTLSamplerState>>,
    pub(crate) descriptor: SamplerDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeShader {
    pub(crate) library: Retained<ProtocolObject<dyn MTLLibrary>>,
    pub(crate) entry_points: Arc<[MetalEntryPointAbi]>,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroupLayout {
    pub(crate) descriptor: BindGroupLayoutDescriptor,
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
    pub(crate) layout: NativeBindGroupLayout,
    pub(crate) entries: Arc<[NativeBinding]>,
}

#[derive(Clone)]
pub(crate) struct NativeRenderPipeline {
    pub(crate) value: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pub(crate) depth_stencil: Option<Retained<ProtocolObject<dyn MTLDepthStencilState>>>,
    pub(crate) primitive: PrimitiveState,
    pub(crate) depth_bias: DepthBiasState,
    pub(crate) vertex_buffer_slots: Arc<[u16]>,
    pub(crate) immediate_data_size: u32,
    pub(crate) color_formats: Arc<[Option<acacia_rhi::TextureFormat>]>,
    pub(crate) depth_stencil_format: Option<acacia_rhi::TextureFormat>,
    pub(crate) sample_count: u32,
    pub(crate) vertex_abi: MetalEntryPointAbi,
    pub(crate) fragment_abi: Option<MetalEntryPointAbi>,
}

#[derive(Clone)]
pub(crate) struct NativeComputePipeline {
    pub(crate) value: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(crate) abi: MetalEntryPointAbi,
    pub(crate) workgroup_size: [u32; 3],
    pub(crate) immediate_data_size: u32,
}

#[derive(Clone)]
pub(crate) struct NativeQuerySet {
    pub(crate) buffer: NativeBuffer,
    pub(crate) descriptor: QuerySetDescriptor,
}

pub(crate) struct NativeSurface {
    pub(crate) state: Mutex<NativeSurfaceState>,
    pub(crate) _target: acacia_rhi::SharedSurfaceTarget,
}

pub(crate) struct NativeSurfaceState {
    pub(crate) layer: Retained<CAMetalLayer>,
    pub(crate) configuration: Option<SurfaceConfiguration>,
}

// CAMetalLayer access is serialized by `state`; the AppKit view is touched
// only during main-thread surface creation and retained without messaging
// afterward.
unsafe impl Send for NativeSurface {}
unsafe impl Sync for NativeSurface {}

pub(crate) struct NativeSurfaceFrame {
    pub(crate) surface: SurfaceHandle,
    pub(crate) texture: TextureHandle,
    pub(crate) drawable: Retained<ProtocolObject<dyn CAMetalDrawable>>,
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

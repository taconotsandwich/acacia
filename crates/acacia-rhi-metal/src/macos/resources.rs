use std::{
    ops::{Deref, Range},
    ptr::NonNull,
    sync::Arc,
};

use acacia_rhi::{
    BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutHandle, BufferDescriptor, BufferHandle,
    ComputePipelineDescriptor, Extent3d, QuerySetDescriptor, RenderPipelineDescriptor, SamplerDescriptor,
    ShaderAbiEntry, SubmissionId, SurfaceConfiguration, SurfaceFrameHandle, SurfaceHandle, TextureAspect,
    TextureDescriptor, TextureDimension, TextureHandle, TextureViewDescriptor, TextureViewDimension,
    validation::{BoundBufferSizes, DynamicBinding, ShaderBindingRequirement},
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSError, NSRange, NSString};
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLComputePipelineState, MTLCounterSampleBuffer,
    MTLDepthStencilState, MTLLibrary, MTLRenderPipelineState, MTLResource, MTLSamplerState, MTLStorageMode, MTLTexture,
};
use objc2_quartz_core::CAMetalDrawable;
use parking_lot::Mutex;

use crate::abi::MetalEntryPointExtension;

#[derive(Clone)]
pub(crate) struct NativeBuffer {
    pub(crate) value: MetalBuffer,
    pub(crate) descriptor: Arc<BufferDescriptor>,
    /// The latest submission that used this buffer.
    pub(crate) last_submission: Option<SubmissionId>,
}

#[derive(Clone)]
pub(crate) struct NativeTexture {
    pub(crate) value: MetalTexture,
    pub(crate) descriptor: Arc<TextureDescriptor>,
    pub(crate) surface_frame: Option<SurfaceFrameHandle>,
}

#[derive(Clone)]
pub(crate) struct NativeTextureView {
    pub(crate) value: MetalTexture,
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
    Buffer { value: MetalBuffer, offset: u64, size: u64 },
    Sampler(Retained<ProtocolObject<dyn MTLSamplerState>>),
    Texture(MetalTexture),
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
    pub(crate) buffer: MetalCounterSampleBuffer,
    pub(crate) last_writes: Arc<Mutex<Vec<Option<SubmissionId>>>>,
}

/// A Metal buffer, whose clones tables, bind groups and submissions hold at once.
///
/// Its own methods are reached only through the calls here; `argument` hands it to encoder and
/// descriptor setters.
#[derive(Clone)]
pub(crate) struct MetalBuffer(Retained<ProtocolObject<dyn MTLBuffer>>);

// SAFETY: Apple documents no thread rules for MTLBuffer; its headers only declare `label`,
// `storageMode` and `length` atomic. Clones of one buffer can sit on several threads, so Send
// already allows concurrent use, and the backend bounds it. Off the thread holding api_gate, only
// map_buffer reaches a buffer: it reads `storage_mode` of a clone it took under the gate, and
// calls `bytes` on a readback copy it alone holds. Those read `storageMode`, `length` and
// `contents`, which Metal fixes when it creates the buffer. Every other call (`set_label` on a pooled staging buffer, `did_modify_range`, and the
// encoder and descriptor calls `argument` feeds) runs on the thread holding api_gate, so on one
// thread at a time. A clone may be released, even last, on any thread; Apple documents no thread
// rules for that either.
unsafe impl Send for MetalBuffer {}
// SAFETY: a shared reference reaches only the calls above, under the same rules.
unsafe impl Sync for MetalBuffer {}

impl MetalBuffer {
    /// Wraps a buffer this thread just created, labeling it first.
    pub(crate) fn new(value: Retained<ProtocolObject<dyn MTLBuffer>>, label: Option<&str>) -> Self {
        if let Some(label) = label {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Self(value)
    }

    /// Relabels a buffer no other thread holds, such as a staging buffer from the pool.
    pub(crate) fn set_label(&mut self, label: &str) {
        self.0.setLabel(Some(&NSString::from_str(label)));
    }

    pub(crate) fn storage_mode(&self) -> MTLStorageMode {
        self.0.storageMode()
    }

    /// The CPU-visible bytes of `range`, or None when the range is reversed, runs past the end of
    /// the buffer, or the buffer's storage is out of the CPU's reach.
    ///
    /// Reading or writing through the pointer is the caller's to order against the GPU and other
    /// threads.
    pub(crate) fn bytes(&self, range: Range<usize>) -> Option<NonNull<[u8]>> {
        let reachable = matches!(self.0.storageMode(), MTLStorageMode::Shared | MTLStorageMode::Managed);
        if !reachable || range.start > range.end || range.end > self.0.length() {
            return None;
        }
        let start = self.0.contents().cast::<u8>().as_ptr().wrapping_add(range.start);
        NonNull::new(std::ptr::slice_from_raw_parts_mut(start, range.len()))
    }

    /// Tells Metal the host wrote `range` of this managed buffer.
    pub(crate) fn did_modify_range(&self, range: Range<usize>) {
        self.0.didModifyRange(NSRange::new(range.start, range.len()));
    }

    /// The buffer as an argument to an encoder command or a pass-descriptor setter, the only
    /// calls that may take it. The buffer's own setters, such as `setLabel` and
    /// `setPurgeableState`, are never called through it; nothing but convention enforces this,
    /// as objc2-metal's setters need the protocol object itself.
    pub(crate) fn argument(&self) -> &ProtocolObject<dyn MTLBuffer> {
        &self.0
    }
}

/// A Metal texture, whose clones tables, views, bind groups and surface frames hold at once.
///
/// Its own methods are reached only through the calls here; `argument` hands it to encoder and
/// descriptor setters.
#[derive(Clone)]
pub(crate) struct MetalTexture {
    native: Retained<ProtocolObject<dyn MTLTexture>>,
    // Keeping the IOSurface alone does not prevent a decoder pool from
    // reusing its pixels before our last submission retires.
    pixel_buffer: Option<Arc<dyn Send + Sync>>,
}

// SAFETY: Apple documents no thread rules for MTLTexture; its headers only declare `label`
// atomic. Clones of one texture can sit on several threads, so Send already allows concurrent
// use, and the backend bounds it: it calls a texture only on the thread holding api_gate, so on
// one thread at a time, through the view, encoder and descriptor calls `argument` feeds. Off the
// gate a clone is at most released, for which Apple documents no thread rules either.
unsafe impl Send for MetalTexture {}
// SAFETY: a shared reference reaches only the calls above, under the same rules.
unsafe impl Sync for MetalTexture {}

impl MetalTexture {
    /// Wraps a texture this thread just created or took from a drawable, labeling it first.
    pub(crate) fn new(value: Retained<ProtocolObject<dyn MTLTexture>>, label: Option<&str>) -> Self {
        if let Some(label) = label {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Self {
            native: value,
            pixel_buffer: None,
        }
    }

    pub(crate) fn with_pixel_buffer(mut self, owner: Arc<dyn Send + Sync>) -> Self {
        self.pixel_buffer = Some(owner);
        self
    }

    /// The texture as an argument to an encoder command or a pass-descriptor setter, the only
    /// calls that may take it besides creating a view of it. The texture's own setters, such as
    /// `setLabel` and `setPurgeableState`, are never called through it; nothing but convention
    /// enforces this, as objc2-metal's setters need the protocol object itself.
    pub(crate) fn argument(&self) -> &ProtocolObject<dyn MTLTexture> {
        &self.native
    }
}

/// A Metal counter sample buffer, whose clones a query set's copies hold.
#[derive(Clone)]
pub(crate) struct MetalCounterSampleBuffer(Retained<ProtocolObject<dyn MTLCounterSampleBuffer>>);

// SAFETY: Apple documents no thread rules for MTLCounterSampleBuffer. Clones of one sample buffer
// can sit on several threads (the query-set table, the deferred list and a submission being
// encoded), so Send already allows concurrent use, and the backend bounds it: it calls a sample
// buffer only on the thread holding api_gate, so on one thread at a time, when pass descriptors
// and encoders take it during submit and when read_timestamps resolves it. Off the gate a clone
// is at most released, for which Apple documents no thread rules either.
unsafe impl Send for MetalCounterSampleBuffer {}

impl MetalCounterSampleBuffer {
    pub(crate) fn new(value: Retained<ProtocolObject<dyn MTLCounterSampleBuffer>>) -> Self {
        Self(value)
    }
}

impl Deref for MetalCounterSampleBuffer {
    type Target = ProtocolObject<dyn MTLCounterSampleBuffer>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// A command buffer after its commit, which is only waited on and asked how it ended.
#[derive(Clone)]
pub(crate) struct CommittedCommandBuffer(Retained<ProtocolObject<dyn MTLCommandBuffer>>);

// SAFETY: the Metal Programming Guide says "Only one CPU thread can access a command buffer at
// time." The thread that creates a command buffer alone encodes and commits it, before this
// wrapper exists; afterwards the wrapper allows only `status`, `error` and `wait_until_completed`.
// Clones do reach two threads at once: poll(WaitFor) waits on one outside api_gate while another
// thread may read status and error in reap_completed. Apple documents nothing about that overlap.
// MTLCommandBuffer.h declares `status` and `error` atomic and read-only, and Metal itself hands
// committed command buffers to completion handlers on threads of its own; the backend relies on
// those reads and the wait being safe together.
unsafe impl Send for CommittedCommandBuffer {}

impl CommittedCommandBuffer {
    /// Commits `command_buffer`, which this thread alone created and encoded.
    pub(crate) fn commit(command_buffer: Retained<ProtocolObject<dyn MTLCommandBuffer>>) -> Self {
        command_buffer.commit();
        Self(command_buffer)
    }

    pub(crate) fn status(&self) -> MTLCommandBufferStatus {
        self.0.status()
    }

    pub(crate) fn error(&self) -> Option<Retained<NSError>> {
        self.0.error()
    }

    pub(crate) fn wait_until_completed(&self) {
        self.0.waitUntilCompleted();
    }
}

pub(crate) struct NativeSurface {
    pub(crate) configuration: Mutex<Option<SurfaceConfiguration>>,
    pub(crate) acquisition: crate::acquisition::Acquisition<SurfaceConfiguration, AcquiredDrawable>,
}

/// A drawable from `nextDrawable`, which one thread at a time owns.
pub(crate) struct AcquiredDrawable(pub(crate) Retained<ProtocolObject<dyn CAMetalDrawable>>);
// SAFETY: Apple documents no thread rules for CAMetalDrawable. This wrapper is neither Clone nor
// Sync, so only its owner reaches the drawable. The acquisition worker hands it through the
// mailbox and keeps no other reference; the surface-frame table then holds it, and the thread
// holding api_gate reads its texture and schedules its presentation.
unsafe impl Send for AcquiredDrawable {}

pub(crate) struct NativeSurfaceFrame {
    pub(crate) surface: SurfaceHandle,
    pub(crate) texture: TextureHandle,
    pub(crate) drawable: AcquiredDrawable,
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

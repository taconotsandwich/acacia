use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

use acacia_rhi::{
    AdapterInfo, BindGroupDescriptor, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutHandle, BufferDescriptor, BufferHandle, BufferReadback,
    ComputePipelineDescriptor, ComputePipelineHandle, ObjectHandle, ObjectKind, OrderedSubmission,
    PollMode, QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor, RenderPipelineHandle,
    RhiDevice, RhiError, RhiFuture, RhiResult, SamplerDescriptor, SamplerHandle, ShaderDescriptor,
    ShaderHandle, SubmissionId, SubmissionProgress, SurfaceCapabilities, SurfaceConfiguration,
    SurfaceDescriptor, SurfaceFrame, SurfaceFrameHandle, SurfaceHandle, TextureDescriptor,
    TextureFormat, TextureHandle, TextureViewDescriptor, TextureViewDimension, TextureViewHandle,
};
use parking_lot::Mutex;

use crate::{
    pipeline_bindings::PipelineBindingRequirement, shader_artifact::ShaderMetadata, table::Table,
};

#[derive(Clone)]
pub(crate) struct NativeBuffer {
    pub(crate) value: wgpu::Buffer,
    pub(crate) descriptor: BufferDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeTexture {
    pub(crate) value: wgpu::Texture,
    pub(crate) descriptor: TextureDescriptor,
    pub(crate) surface_frame: Option<SurfaceFrameHandle>,
}

#[derive(Clone)]
pub(crate) struct NativeTextureView {
    pub(crate) value: wgpu::TextureView,
    pub(crate) texture: TextureHandle,
    pub(crate) descriptor: TextureViewDescriptor,
    pub(crate) format: TextureFormat,
    pub(crate) dimension: TextureViewDimension,
    pub(crate) mip_level_count: u32,
    pub(crate) array_layer_count: u32,
}

#[derive(Clone)]
pub(crate) struct NativeSampler {
    pub(crate) value: wgpu::Sampler,
    pub(crate) descriptor: SamplerDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroupLayout {
    pub(crate) value: wgpu::BindGroupLayout,
    pub(crate) descriptor: BindGroupLayoutDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeQuerySet {
    pub(crate) value: wgpu::QuerySet,
    pub(crate) descriptor: QuerySetDescriptor,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroup {
    pub(crate) value: wgpu::BindGroup,
    pub(crate) layout: BindGroupLayoutHandle,
    pub(crate) buffers: Vec<BufferHandle>,
    pub(crate) dynamic_bindings: Vec<NativeDynamicBinding>,
    pub(crate) buffer_sizes: Vec<NativeBoundBufferSizes>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NativeDynamicBinding {
    pub(crate) binding: u32,
    pub(crate) base_offset: u64,
    pub(crate) binding_size: u64,
    pub(crate) buffer_size: u64,
    pub(crate) alignment: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NativeBoundBufferSizes {
    pub(crate) binding: u32,
    pub(crate) sizes: Vec<u64>,
}

#[derive(Clone)]
pub(crate) struct NativeShader {
    pub(crate) value: wgpu::ShaderModule,
    pub(crate) metadata: ShaderMetadata,
}

#[derive(Clone)]
pub(crate) struct NativePipelineLayoutMetadata {
    pub(crate) bind_group_layouts: Vec<BindGroupLayoutHandle>,
    pub(crate) binding_requirements: Vec<PipelineBindingRequirement>,
    pub(crate) immediate_size: u32,
}

#[derive(Clone)]
pub(crate) struct NativeRenderPipeline {
    pub(crate) value: wgpu::RenderPipeline,
    pub(crate) descriptor: RenderPipelineDescriptor,
    pub(crate) layout: NativePipelineLayoutMetadata,
}

#[derive(Clone)]
pub(crate) struct NativeComputePipeline {
    pub(crate) value: wgpu::ComputePipeline,
    pub(crate) layout: NativePipelineLayoutMetadata,
}

pub(crate) struct NativeSurface {
    pub(crate) owned: crate::surface::OwnedSurface,
    pub(crate) configuration: Mutex<Option<SurfaceConfiguration>>,
}

pub(crate) struct NativeSurfaceFrame {
    pub(crate) surface: SurfaceHandle,
    pub(crate) texture: TextureHandle,
    pub(crate) value: wgpu::SurfaceTexture,
}

pub(crate) struct SubmissionState {
    pub(crate) next_id: u64,
    pub(crate) latest_submitted: Option<SubmissionId>,
    pub(crate) native_indices: VecDeque<(SubmissionId, wgpu::SubmissionIndex)>,
}

pub(crate) struct DeferredObject {
    pub(crate) retire_after: Option<SubmissionId>,
    pub(crate) _resource: DeferredResource,
}

#[allow(dead_code)]
pub(crate) enum DeferredResource {
    Buffer(NativeBuffer),
    Texture(NativeTexture),
    TextureView(NativeTextureView),
    Sampler(NativeSampler),
    Shader(NativeShader),
    RenderPipeline(NativeRenderPipeline),
    ComputePipeline(NativeComputePipeline),
    BindGroup(NativeBindGroup),
    BindGroupLayout(NativeBindGroupLayout),
    QuerySet(NativeQuerySet),
    Surface(Arc<NativeSurface>),
}

pub(crate) struct WgpuDevice {
    api_gate: Mutex<()>,
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) info: AdapterInfo,
    pub(crate) lost: Arc<Mutex<Option<String>>>,
    pub(crate) buffers: Mutex<Table<NativeBuffer>>,
    pub(crate) textures: Mutex<Table<NativeTexture>>,
    pub(crate) texture_views: Mutex<Table<NativeTextureView>>,
    pub(crate) samplers: Mutex<Table<NativeSampler>>,
    pub(crate) shaders: Mutex<Table<NativeShader>>,
    pub(crate) bind_group_layouts: Mutex<Table<NativeBindGroupLayout>>,
    pub(crate) bind_groups: Mutex<Table<NativeBindGroup>>,
    pub(crate) render_pipelines: Mutex<Table<NativeRenderPipeline>>,
    pub(crate) compute_pipelines: Mutex<Table<NativeComputePipeline>>,
    pub(crate) query_sets: Mutex<Table<NativeQuerySet>>,
    pub(crate) surfaces: Mutex<Table<Arc<NativeSurface>>>,
    pub(crate) surface_frames: Mutex<Table<NativeSurfaceFrame>>,
    pub(crate) submissions: Mutex<SubmissionState>,
    pub(crate) completed_submission: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) deferred: Mutex<Vec<DeferredObject>>,
    pub(crate) active_readbacks: Mutex<HashSet<u64>>,
}

impl WgpuDevice {
    pub(crate) fn new(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: AdapterInfo,
    ) -> Self {
        let lost = Arc::new(Mutex::new(None));
        let lost_callback = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            *lost_callback.lock() = Some(format!("{reason:?}: {message}"));
        });
        Self {
            api_gate: Mutex::new(()),
            instance,
            adapter,
            device,
            queue,
            info,
            lost,
            buffers: Mutex::new(Table::new(ObjectKind::Buffer, 1)),
            textures: Mutex::new(Table::new(ObjectKind::Texture, 2)),
            texture_views: Mutex::new(Table::new(ObjectKind::TextureView, 3)),
            samplers: Mutex::new(Table::new(ObjectKind::Sampler, 4)),
            shaders: Mutex::new(Table::new(ObjectKind::Shader, 5)),
            render_pipelines: Mutex::new(Table::new(ObjectKind::RenderPipeline, 6)),
            compute_pipelines: Mutex::new(Table::new(ObjectKind::ComputePipeline, 7)),
            bind_groups: Mutex::new(Table::new(ObjectKind::BindGroup, 8)),
            bind_group_layouts: Mutex::new(Table::new(ObjectKind::BindGroupLayout, 9)),
            query_sets: Mutex::new(Table::new(ObjectKind::QuerySet, 10)),
            surfaces: Mutex::new(Table::new(ObjectKind::Surface, 11)),
            surface_frames: Mutex::new(Table::new(ObjectKind::Surface, 12)),
            submissions: Mutex::new(SubmissionState {
                next_id: 1,
                latest_submitted: None,
                native_indices: VecDeque::new(),
            }),
            completed_submission: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            deferred: Mutex::new(Vec::new()),
            active_readbacks: Mutex::new(HashSet::new()),
        }
    }

    pub(crate) fn check_lost(&self) -> RhiResult<()> {
        if let Some(reason) = self.lost.lock().clone() {
            Err(RhiError::DeviceLost { reason })
        } else {
            Ok(())
        }
    }

    pub(crate) fn serialized<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = self.api_gate.lock();
        operation()
    }
}

impl RhiDevice for WgpuDevice {
    fn adapter_info(&self) -> &AdapterInfo {
        &self.info
    }
    fn create_buffer(&self, d: &BufferDescriptor) -> RhiResult<BufferHandle> {
        self.serialized(|| self.create_buffer_impl(d))
    }
    fn create_texture(&self, d: &TextureDescriptor) -> RhiResult<TextureHandle> {
        self.serialized(|| self.create_texture_impl(d))
    }
    fn create_texture_view(
        &self,
        t: TextureHandle,
        d: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        self.serialized(|| self.create_texture_view_impl(t, d))
    }
    fn create_sampler(&self, d: &SamplerDescriptor) -> RhiResult<SamplerHandle> {
        self.serialized(|| self.create_sampler_impl(d))
    }
    fn create_shader(&self, d: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        self.serialized(|| self.create_shader_impl(d))
    }
    fn create_bind_group_layout(
        &self,
        d: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        self.serialized(|| self.create_bind_group_layout_impl(d))
    }
    fn create_bind_group(&self, d: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        self.serialized(|| self.create_bind_group_impl(d))
    }
    fn create_render_pipeline(
        &self,
        d: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        self.serialized(|| self.create_render_pipeline_impl(d))
    }
    fn create_compute_pipeline(
        &self,
        d: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        self.serialized(|| self.create_compute_pipeline_impl(d))
    }
    fn create_query_set(&self, d: &QuerySetDescriptor) -> RhiResult<QuerySetHandle> {
        self.serialized(|| self.create_query_set_impl(d))
    }
    fn destroy(&self, object: ObjectHandle) -> RhiResult<()> {
        self.serialized(|| self.destroy_impl(object))
    }
    fn submit(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        self.serialized(|| self.submit_impl(submission))
    }
    fn poll(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        self.serialized(|| self.poll_impl(mode))
    }
    fn read_buffer(&self, request: BufferReadback) -> RhiFuture<'_, RhiResult<Vec<u8>>> {
        self.serialized(|| self.read_buffer_impl(request))
    }
    fn create_surface(&self, d: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        self.serialized(|| self.create_surface_impl(d))
    }
    fn surface_capabilities(&self, s: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        self.serialized(|| self.surface_capabilities_impl(s))
    }
    fn configure_surface(&self, s: SurfaceHandle, c: &SurfaceConfiguration) -> RhiResult<()> {
        self.serialized(|| self.configure_surface_impl(s, c))
    }
    fn acquire_surface_frame(&self, s: SurfaceHandle) -> RhiResult<SurfaceFrame> {
        self.serialized(|| self.acquire_surface_frame_impl(s))
    }
    fn present_surface_frame(&self, f: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(f, true))
    }
    fn discard_surface_frame(&self, f: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(f, false))
    }
}

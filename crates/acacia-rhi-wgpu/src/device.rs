use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

use acacia_rhi::{
    table::Table,
    validation::{BoundBufferSizes, DynamicBinding, ShaderBindingRequirement},
    AdapterInfo, BindGroupDescriptor, BindGroupEntry, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutHandle, BufferDescriptor, BufferHandle, BufferReadback, BufferVisit,
    ComputePipelineDescriptor, ComputePipelineHandle, Fact, ObjectHandle, ObjectKind,
    OrderedSubmission, PollMode, QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor,
    RenderPipelineHandle, RhiDevice, RhiError, RhiFuture, RhiResult, SamplerDescriptor,
    SamplerHandle, ShaderDescriptor, ShaderHandle, SubmissionId, SubmissionProgress,
    SurfaceCapabilities, SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceFrameHandle,
    SurfaceHandle, TextureDescriptor, TextureFormat, TextureHandle, TextureViewDescriptor,
    TextureViewDimension, TextureViewHandle, VideoDecodeProfile,
};
use parking_lot::Mutex;

use crate::shader_artifact::ShaderMetadata;

#[derive(Clone, Copy, Debug)]
pub(crate) struct VideoQueueSelection {
    pub(crate) family_index: u32,
    pub(crate) queue_index: u32,
}

#[derive(Clone)]
pub(crate) struct NativeBuffer {
    pub(crate) value: wgpu::Buffer,
    pub(crate) descriptor: Arc<BufferDescriptor>,
}

#[derive(Clone)]
pub(crate) struct NativeTexture {
    pub(crate) value: wgpu::Texture,
    pub(crate) descriptor: Arc<TextureDescriptor>,
    pub(crate) surface_frame: Option<SurfaceFrameHandle>,
}

#[derive(Clone)]
pub(crate) struct NativeTextureView {
    pub(crate) value: wgpu::TextureView,
    pub(crate) texture: TextureHandle,
    pub(crate) descriptor: Arc<TextureViewDescriptor>,
    pub(crate) format: TextureFormat,
    pub(crate) dimension: TextureViewDimension,
    pub(crate) mip_level_count: u32,
    pub(crate) array_layer_count: u32,
}

#[derive(Clone)]
pub(crate) struct NativeSampler {
    pub(crate) value: wgpu::Sampler,
    pub(crate) descriptor: Arc<SamplerDescriptor>,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroupLayout {
    pub(crate) value: wgpu::BindGroupLayout,
    pub(crate) descriptor: Arc<BindGroupLayoutDescriptor>,
}

#[derive(Clone)]
pub(crate) struct NativeQuerySet {
    pub(crate) value: wgpu::QuerySet,
    pub(crate) descriptor: Arc<QuerySetDescriptor>,
}

#[derive(Clone)]
pub(crate) struct NativeBindGroup {
    pub(crate) value: wgpu::BindGroup,
    pub(crate) layout: BindGroupLayoutHandle,
    /// The descriptor's own entries, kept verbatim. Validation never needed them; the access
    /// walk does, because a `BindGroupHandle` alone does not say which textures it names.
    pub(crate) entries: Arc<[BindGroupEntry]>,
    pub(crate) buffers: Vec<BufferHandle>,
    pub(crate) dynamic_bindings: Vec<DynamicBinding>,
    pub(crate) buffer_sizes: Vec<BoundBufferSizes>,
}

#[derive(Clone)]
pub(crate) struct NativeShader {
    pub(crate) value: wgpu::ShaderModule,
    pub(crate) metadata: ShaderMetadata,
}

#[derive(Clone)]
pub(crate) struct NativePipelineLayoutMetadata {
    pub(crate) binding_requirements: Arc<[ShaderBindingRequirement]>,
}

#[derive(Clone)]
pub(crate) struct NativeRenderPipeline {
    pub(crate) value: wgpu::RenderPipeline,
    pub(crate) descriptor: Arc<RenderPipelineDescriptor>,
    pub(crate) layout: NativePipelineLayoutMetadata,
}

#[derive(Clone)]
pub(crate) struct NativeComputePipeline {
    pub(crate) value: wgpu::ComputePipeline,
    pub(crate) descriptor: Arc<ComputePipelineDescriptor>,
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
    #[cfg(target_arch = "wasm32")]
    data: send_wrapper::SendWrapper<WgpuDeviceData>,
    #[cfg(not(target_arch = "wasm32"))]
    data: WgpuDeviceData,
}

// Browser GPU handles belong to the JS thread that created them, even when
// another Wasm thread exists for audio. Every access below passes through the
// checked dereference; dropping on another thread is rejected by SendWrapper.
// Native devices retain their ordinary Send + Sync data without this guard.
impl std::ops::Deref for WgpuDevice {
    type Target = WgpuDeviceData;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

pub(crate) struct WgpuDeviceData {
    api_gate: Mutex<()>,
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) video_queue: Option<VideoQueueSelection>,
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
    pub(crate) transfers: acacia_rhi::TransferCounters,
    pub(crate) deferred: Mutex<Vec<DeferredObject>>,
    pub(crate) active_readbacks: Mutex<HashSet<u64>>,
    pub(crate) timestamp_readbacks:
        Mutex<HashMap<u64, crate::timestamps::PendingTimestampReadback>>,
}

impl WgpuDevice {
    pub(crate) fn new(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        video_queue: Option<VideoQueueSelection>,
        info: AdapterInfo,
    ) -> Self {
        let lost = Arc::new(Mutex::new(None));
        #[cfg(target_arch = "wasm32")]
        device.on_uncaptured_error(Arc::new(|error| {
            tracing::error!("uncaptured WebGPU error: {error}");
        }));
        let lost_callback = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            *lost_callback.lock() = Some(format!("{reason:?}: {message}"));
        });
        let data = WgpuDeviceData {
            api_gate: Mutex::new(()),
            instance,
            adapter,
            device,
            queue,
            video_queue,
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
            transfers: acacia_rhi::TransferCounters::default(),
            deferred: Mutex::new(Vec::new()),
            active_readbacks: Mutex::new(HashSet::new()),
            timestamp_readbacks: Mutex::new(HashMap::new()),
        };
        #[cfg(target_arch = "wasm32")]
        let data = send_wrapper::SendWrapper::new(data);
        Self { data }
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

/// The graphics API wgpu drives `device` through, or `None` when `device` is
/// not a wgpu device.
pub fn graphics_api(device: &dyn RhiDevice) -> Option<&'static str> {
    let device = device.as_any().downcast_ref::<WgpuDevice>()?;
    Some(match device.adapter.get_info().backend {
        wgpu::Backend::Noop => "no-op",
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Dx12 => "Direct3D 12",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::BrowserWebGpu => "WebGPU",
    })
}

impl RhiDevice for WgpuDevice {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }

    fn adapter_info(&self) -> &AdapterInfo {
        &self.info
    }

    fn video_decode_profile_support(&self, profile: VideoDecodeProfile) -> RhiResult<Fact<bool>> {
        query_video_decode_profile_support(&self.adapter, profile)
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
    fn map_buffer<'a>(
        &'a self,
        request: BufferReadback,
        visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        self.serialized(move || self.map_buffer_impl(request, visit))
    }
    fn transfer_statistics(&self) -> acacia_rhi::TransferStatistics {
        self.transfers.snapshot()
    }
    fn buffer_idle(&self, buffer: BufferHandle) -> RhiResult<bool> {
        // wgpu does not report which submissions use a buffer.
        self.serialized(|| self.buffers.lock().get(buffer).map(|_| false))
    }
    fn read_timestamps(
        &self,
        request: &acacia_rhi::TimestampReadback,
    ) -> RhiResult<Option<acacia_rhi::TimestampResults>> {
        self.serialized(|| self.read_timestamps_impl(request))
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
    fn acquire_surface_frame(
        &self,
        s: SurfaceHandle,
        _waker: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>> {
        self.serialized(|| self.acquire_surface_frame_impl(s))
            .map(std::task::Poll::Ready)
    }
    fn present_surface_frame(&self, f: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(f, true))
    }
    fn discard_surface_frame(&self, f: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(f, false))
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
fn query_video_decode_profile_support(
    adapter: &wgpu::Adapter,
    profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    // SAFETY: the returned guard is borrowed only for a synchronous,
    // side-effect-free physical-device capability query. No HAL object or raw
    // Vulkan handle is retained or destroyed.
    let Some(adapter) = (unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }) else {
        return Ok(Fact::unavailable());
    };
    let instance = adapter.shared_instance();
    let api_version = instance.instance_api_version().min(
        adapter
            .physical_device_capabilities()
            .properties()
            .api_version,
    );
    // SAFETY: all handles and the available API version come from this live
    // HAL adapter and are borrowed only for the synchronous query.
    unsafe {
        acacia_rhi_ash::video_decode_profile_support(
            instance.entry(),
            instance.raw_instance(),
            adapter.raw_physical_device(),
            api_version,
            profile,
        )
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "windows")))]
fn query_video_decode_profile_support(
    _adapter: &wgpu::Adapter,
    _profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    Ok(Fact::unavailable())
}

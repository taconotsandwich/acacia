use std::{collections::VecDeque, sync::Arc};

use acacia_rhi::{
    AdapterInfo, BindGroupDescriptor, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutHandle, BufferDescriptor, BufferHandle, BufferReadback, BufferVisit,
    ComputePipelineDescriptor, ComputePipelineHandle, Fact, ObjectHandle, ObjectKind,
    OrderedSubmission, PollMode, QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor,
    RenderPipelineHandle, RhiDevice, RhiFuture, RhiResult, SamplerDescriptor, SamplerHandle,
    ShaderDescriptor, ShaderHandle, SubmissionId, SubmissionProgress, SurfaceCapabilities,
    SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceHandle, TextureDescriptor,
    TextureHandle, TextureViewDescriptor, TextureViewHandle, TimestampReadback, TimestampResults,
    TransferCounters, VideoDecodeProfile, table::Table,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDevice};
use parking_lot::Mutex;

use super::resources::{
    DeferredObject, NativeBindGroup, NativeBindGroupLayout, NativeBuffer, NativeComputePipeline,
    NativeQuerySet, NativeRenderPipeline, NativeSampler, NativeShader, NativeSurface,
    NativeSurfaceFrame, NativeTexture, NativeTextureView,
};
use super::timestamps::{TIMESTAMP_FEATURES, TimestampSupport};

pub(crate) struct InflightSubmission {
    pub(crate) id: SubmissionId,
    pub(crate) command_buffer: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    pub(crate) staging: Vec<NativeBuffer>,
    // The retained-reference command buffer also owns its encoded event. Keep an
    // explicit owner through retirement, matching the staging lifetime.
    pub(crate) _timestamp_event: Option<Retained<ProtocolObject<dyn objc2_metal::MTLSharedEvent>>>,
}

pub(crate) struct SubmissionState {
    pub(crate) next_id: u64,
    pub(crate) latest_submitted: Option<SubmissionId>,
    pub(crate) latest_completed: Option<SubmissionId>,
    pub(crate) inflight: VecDeque<InflightSubmission>,
}

pub(crate) struct MetalDevice {
    api_gate: Mutex<()>,
    pub(crate) native: Retained<ProtocolObject<dyn MTLDevice>>,
    pub(crate) queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pub(crate) info: AdapterInfo,
    pub(crate) timestamps: Option<TimestampSupport>,
    #[cfg(test)]
    pub(crate) timestamp_rejection: Option<super::timestamps::TimestampRejection>,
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
    pub(crate) staging_pool: Mutex<Vec<NativeBuffer>>,
    pub(crate) transfers: TransferCounters,
    pub(crate) deferred: Mutex<Vec<DeferredObject>>,
    pub(crate) lost: Mutex<Option<String>>,
}

// SAFETY: the device, its queue and the pipeline, sampler, library, event and counter-set
// objects are Send and Sync upstream. Buffers, textures, counter sample buffers, command buffers
// and drawables are not marked, as Apple gives them no general guarantee. This device never hands
// them out: each lives behind its table's mutex, and clones taken out of a table are only encoded
// into command buffers or have their properties read, which Apple supports from the several
// threads that may encode command buffers at once. A command buffer is encoded and committed by
// the one call that creates it, and afterwards only waited on or asked its status, the only
// calls Apple allows on a committed command buffer. A drawable moves to one thread at a time.
unsafe impl Send for MetalDevice {}
// SAFETY: as for Send. Shared references reach the unmarked objects only under the rules above,
// and api_gate orders the API sequences that span tables (for example, submit and poll ordering
// and the surface-frame lifecycle); it is never held across a blocking GPU wait such as
// `poll(WaitFor)` or a readback's `waitUntilCompleted`.
unsafe impl Sync for MetalDevice {}

impl MetalDevice {
    pub(crate) fn new(
        native: Retained<ProtocolObject<dyn MTLDevice>>,
        queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
        mut info: AdapterInfo,
    ) -> Self {
        // Query the same native gates once here so a rejection retains its precise cause.
        let timestamp_result = TimestampSupport::new(&native);
        #[cfg(test)]
        let timestamp_rejection = timestamp_result.as_ref().err().cloned();
        if let Err(reason) = &timestamp_result {
            tracing::debug!(target: "acacia_rhi_metal::timestamps", ?reason, "timestamps unavailable");
        }
        let timestamps = timestamp_result.ok();
        if let Some(support) = &timestamps {
            info.capabilities.timestamp_period_picoseconds =
                Fact::inferred(support.calibration.period_picoseconds.get());
        } else {
            info.capabilities.features.remove(TIMESTAMP_FEATURES);
            info.capabilities.timestamp_period_picoseconds = Fact::unavailable();
        }
        Self {
            api_gate: Mutex::new(()),
            native,
            queue,
            info,
            timestamps,
            #[cfg(test)]
            timestamp_rejection,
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
                latest_completed: None,
                inflight: VecDeque::new(),
            }),
            staging_pool: Mutex::new(Vec::new()),
            transfers: TransferCounters::default(),
            deferred: Mutex::new(Vec::new()),
            lost: Mutex::new(None),
        }
    }

    pub(crate) fn serialized<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = self.api_gate.lock();
        operation()
    }
}

impl RhiDevice for MetalDevice {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }

    fn adapter_info(&self) -> &AdapterInfo {
        &self.info
    }

    fn video_decode_profile_support(&self, _profile: VideoDecodeProfile) -> RhiResult<Fact<bool>> {
        Ok(Fact::unavailable())
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle> {
        self.serialized(|| self.create_buffer_impl(descriptor))
    }

    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle> {
        self.serialized(|| self.create_texture_impl(descriptor))
    }

    fn create_shared_texture(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<(TextureHandle, acacia_rhi::SharedTextureMemory)> {
        self.serialized(|| self.create_shared_texture_impl(descriptor))
    }

    fn import_shared_texture(
        &self,
        descriptor: &TextureDescriptor,
        memory: acacia_rhi::SharedTextureMemory,
    ) -> RhiResult<TextureHandle> {
        self.serialized(|| self.import_shared_texture_impl(descriptor, memory))
    }

    fn create_texture_view(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        self.serialized(|| self.create_texture_view_impl(texture, descriptor))
    }

    fn create_sampler(&self, descriptor: &SamplerDescriptor) -> RhiResult<SamplerHandle> {
        self.serialized(|| self.create_sampler_impl(descriptor))
    }

    fn create_shader(&self, descriptor: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        self.serialized(|| self.create_shader_impl(descriptor))
    }

    fn create_bind_group_layout(
        &self,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        self.serialized(|| self.create_bind_group_layout_impl(descriptor))
    }

    fn create_bind_group(&self, descriptor: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        self.serialized(|| self.create_bind_group_impl(descriptor))
    }

    fn create_render_pipeline(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        self.serialized(|| self.create_render_pipeline_impl(descriptor))
    }

    fn create_compute_pipeline(
        &self,
        descriptor: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        self.serialized(|| self.create_compute_pipeline_impl(descriptor))
    }

    fn create_query_set(&self, descriptor: &QuerySetDescriptor) -> RhiResult<QuerySetHandle> {
        self.serialized(|| self.create_query_set_impl(descriptor))
    }

    fn destroy(&self, object: ObjectHandle) -> RhiResult<()> {
        self.serialized(|| self.destroy_impl(object))
    }

    fn submit(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        self.serialized(|| self.submit_impl(submission, &[]))
    }
    fn submit_with_present(
        &self,
        submission: OrderedSubmission,
        surface_frames: &[acacia_rhi::SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
        self.serialized(|| self.submit_impl(submission, surface_frames))
    }

    fn poll(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        match mode {
            PollMode::WaitFor(target) => {
                let command_buffer = self.serialized(|| self.poll_wait_command_buffer(target))?;
                if let Some(command_buffer) = command_buffer {
                    command_buffer.waitUntilCompleted();
                }
                self.serialized(|| self.poll_impl(PollMode::Poll))
            }
            PollMode::Poll => self.serialized(|| self.poll_impl(mode)),
        }
    }

    fn map_buffer<'a>(
        &'a self,
        request: BufferReadback,
        visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        self.map_buffer_impl(request, visit)
    }

    fn transfer_statistics(&self) -> acacia_rhi::TransferStatistics {
        self.transfers.snapshot()
    }

    fn buffer_idle(&self, buffer: BufferHandle) -> RhiResult<bool> {
        self.serialized(|| self.buffer_idle_impl(buffer))
    }

    fn read_timestamps(&self, request: &TimestampReadback) -> RhiResult<Option<TimestampResults>> {
        self.serialized(|| self.read_timestamps_impl(request))
    }

    fn create_surface(&self, descriptor: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        self.serialized(|| self.create_surface_impl(descriptor))
    }

    fn surface_capabilities(&self, surface: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        self.serialized(|| self.surface_capabilities_impl(surface))
    }

    fn configure_surface(
        &self,
        surface: SurfaceHandle,
        configuration: &SurfaceConfiguration,
    ) -> RhiResult<()> {
        self.serialized(|| self.configure_surface_impl(surface, configuration))
    }

    fn acquire_surface_frame(
        &self,
        surface: SurfaceHandle,
        waker: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>> {
        self.serialized(|| self.acquire_surface_frame_impl(surface, waker))
    }

    fn present_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(frame, true))
    }

    fn discard_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()> {
        self.serialized(|| self.finish_surface_frame(frame, false))
    }
}

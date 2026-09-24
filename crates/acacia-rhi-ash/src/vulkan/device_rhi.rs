use acacia_rhi::{
    AdapterInfo, BindGroupDescriptor, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutHandle, BufferDescriptor, BufferHandle, BufferReadback, BufferVisit,
    ComputePipelineDescriptor, ComputePipelineHandle, Fact, ObjectHandle, OrderedSubmission,
    PollMode, QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor, RenderPipelineHandle,
    RhiDevice, RhiFuture, RhiResult, SamplerDescriptor, SamplerHandle, ShaderDescriptor,
    ShaderHandle, SubmissionId, SubmissionProgress, SurfaceCapabilities, SurfaceConfiguration,
    SurfaceDescriptor, SurfaceFrame, SurfaceFrameHandle, SurfaceHandle, TextureDescriptor,
    TextureHandle, TextureViewDescriptor, TextureViewHandle, VideoDecodeProfile,
};

use super::device::VulkanDevice;

// Trait dispatch stays thin; implementation details live in responsibility-specific modules.
impl RhiDevice for VulkanDevice {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }

    fn adapter_info(&self) -> &AdapterInfo {
        self.adapter()
    }

    fn video_decode_profile_support(&self, profile: VideoDecodeProfile) -> RhiResult<Fact<bool>> {
        // SAFETY: the physical device and effective API version belong to the
        // live instance owned by this device.
        unsafe {
            acacia_vulkan_video_capabilities::video_decode_profile_support(
                self.owner.instance().entry(),
                self.owner.instance().raw(),
                self.owner.physical_device(),
                self.owner.api_version(),
                profile,
            )
        }
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle> {
        self.serialized(|| self.create_buffer_impl(descriptor))
    }

    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle> {
        self.serialized(|| self.create_texture_impl(descriptor))
    }

    #[cfg(unix)]
    fn create_shared_texture(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<(TextureHandle, acacia_rhi::SharedTextureMemory)> {
        self.serialized(|| self.create_shared_texture_impl(descriptor))
    }

    #[cfg(unix)]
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
        surface_frames: &[SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
        self.serialized(|| self.submit_impl(submission, surface_frames))
    }

    fn poll(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        self.poll_impl(mode)
    }

    fn map_buffer<'a>(
        &'a self,
        request: BufferReadback,
        visit: BufferVisit<'a>,
    ) -> RhiFuture<'a, RhiResult<()>> {
        self.map_buffer_impl(request, visit)
    }

    fn transfer_statistics(&self) -> acacia_rhi::TransferStatistics {
        self.owner.transfers.snapshot()
    }

    fn buffer_idle(&self, buffer: BufferHandle) -> RhiResult<bool> {
        self.buffer_idle_impl(buffer)
    }

    fn read_timestamps(
        &self,
        request: &acacia_rhi::TimestampReadback,
    ) -> RhiResult<Option<acacia_rhi::TimestampResults>> {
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
        _waker: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>> {
        self.serialized(|| self.acquire_surface_frame_impl(surface))
            .map(std::task::Poll::Ready)
    }

    fn present_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()> {
        self.finish_surface_frame(frame, true)
    }

    fn discard_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()> {
        self.finish_surface_frame(frame, false)
    }
}

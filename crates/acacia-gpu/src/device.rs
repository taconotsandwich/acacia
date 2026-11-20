mod buffer_readback;
mod completion;
mod initialization;

#[cfg(test)]
thread_local! {
    static POLL_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn poll_calls_on_this_thread() -> u64 {
    POLL_CALLS.with(std::cell::Cell::get)
}

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;
#[cfg(any(feature = "editor-backend", test))]
use acacia_rhi::RhiBackendFactory;
use acacia_rhi::{
    AdapterInfo, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, MemoryIntent, PollMode,
    RhiDevice, SharedSurfaceTarget, SubmissionId, SubmissionProgress, TextureFormat,
    TextureFormatCapabilities, VideoDecodeProfile, WindowSurfaceTarget,
};

use crate::api::{
    BindGroup, BindGroupDescriptor, BindGroupLayout, BindGroupLayoutDescriptor, Buffer,
    BufferDescriptor, BufferInitDescriptor, CommandBuffer, CommandEncoder,
    CommandEncoderDescriptor, CommandResources, ComputePipeline, ComputePipelineDescriptor,
    PipelineLayout, PipelineLayoutDescriptor, QuerySet, QuerySetDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, SamplerDescriptor, ShaderModule, ShaderModuleDescriptor,
    TexelCopyBufferLayout, TexelCopyTextureInfo, Texture, TextureDescriptor,
};
use crate::error::GpuError;
use crate::selection::{
    BackendProvider, GraphicsConfig, LinkedBackend, SelectedDevice, SelectionDiagnostics,
};
use crate::surface::{Surface, SurfaceAlpha, SurfacePresentationRegistry};

pub const BINDLESS_TEXTURE_ARRAY_SIZE: u32 = 64;

/// Identifies a device while it lives. Every object created on a device keeps
/// it alive, so an id taken alongside a live object names only that device.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GpuDeviceId(usize);

#[derive(Clone)]
pub struct GpuDevice {
    pub(crate) wait_for_pipelines: bool,
    pub(crate) pipelines: crate::PipelineCache,
    raw: Arc<dyn RhiDevice>,
    adapter: Arc<AdapterInfo>,
    backend: LinkedBackend,
    diagnostics: Arc<SelectionDiagnostics>,
    latest_submission: Arc<Mutex<Option<SubmissionId>>>,
    completion: Arc<completion::SubmissionCompletions>,
    device_lost: Arc<AtomicBool>,
    surface_presentations: SurfacePresentationRegistry,
}

impl Resource for GpuDevice {}

impl GpuDevice {
    /// Select deterministic pipeline readiness for this device clone and its resources.
    /// Compilation still runs on the compiler worker; waiting is intended for loading and tests.
    #[must_use]
    pub fn with_pipeline_waiting(mut self, wait: bool) -> Self {
        self.wait_for_pipelines = wait;
        self
    }

    pub fn pipeline_cache(&self) -> crate::PipelineCache {
        self.pipelines.for_device(self.id())
    }
    /// The same for every clone of this device.
    #[must_use]
    pub fn id(&self) -> GpuDeviceId {
        GpuDeviceId(Arc::as_ptr(&self.raw).cast::<()>().addr())
    }

    #[must_use]
    pub fn backend(&self) -> &LinkedBackend {
        &self.backend
    }

    #[must_use]
    pub fn selection_diagnostics(&self) -> &SelectionDiagnostics {
        &self.diagnostics
    }

    #[must_use]
    pub fn adapter_info(&self) -> &AdapterInfo {
        &self.adapter
    }

    /// The graphics API wgpu drives this device through, or `None` when the
    /// device runs on a native backend.
    #[must_use]
    pub fn wgpu_api(&self) -> Option<&'static str> {
        #[cfg(any(
            feature = "wgpu-alternative",
            not(any(target_os = "macos", target_os = "linux", target_os = "windows"))
        ))]
        {
            acacia_rhi_wgpu::graphics_api(self.raw.as_ref())
        }
        #[cfg(not(any(
            feature = "wgpu-alternative",
            not(any(target_os = "macos", target_os = "linux", target_os = "windows"))
        )))]
        {
            None
        }
    }

    /// How the CPU writes submitted to this device reached their destinations.
    #[must_use]
    pub fn transfer_statistics(&self) -> acacia_rhi::TransferStatistics {
        self.raw.transfer_statistics()
    }

    /// Whether every submission that used `buffer` has completed. Never waits. A
    /// backend that does not track buffer use answers `false`.
    pub fn buffer_idle(&self, buffer: &Buffer) -> Result<bool, GpuError> {
        self.checked(self.raw.buffer_idle(buffer.raw()))
    }

    /// Returns the Vulkan device this device renders on when it is the native
    /// Vulkan backend, and `None` for any other backend.
    ///
    /// The returned value retains this RHI device. It exposes only borrowed
    /// native handles and never transfers ownership of renderer resources.
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub fn vulkan_interop(&self) -> Option<acacia_rhi_ash::VulkanInterop> {
        acacia_rhi_ash::VulkanInterop::from_rhi(Arc::clone(&self.raw))
    }

    #[must_use]
    pub fn capabilities(&self) -> &GraphicsCapabilities {
        &self.adapter.capabilities
    }

    #[must_use]
    pub fn limits(&self) -> &GraphicsLimits {
        &self.adapter.capabilities.limits
    }

    #[must_use]
    pub fn features(&self) -> GraphicsFeatures {
        self.adapter.capabilities.features
    }

    pub fn video_decode_profile_support(
        &self,
        profile: VideoDecodeProfile,
    ) -> Result<Option<bool>, GpuError> {
        self.checked(self.raw.video_decode_profile_support(profile))
            .map(|support| support.value().copied())
    }

    #[must_use]
    pub fn texture_format_capabilities(
        &self,
        format: TextureFormat,
    ) -> Option<&TextureFormatCapabilities> {
        self.adapter
            .capabilities
            .formats
            .iter()
            .find(|capabilities| capabilities.format == format)
    }

    pub fn create_buffer(&self, descriptor: &BufferDescriptor<'_>) -> Result<Buffer, GpuError> {
        self.create_buffer_with_memory(descriptor, None)
    }

    pub fn create_buffer_with_memory(
        &self,
        descriptor: &BufferDescriptor<'_>,
        memory: Option<MemoryIntent>,
    ) -> Result<Buffer, GpuError> {
        let raw_descriptor = descriptor.to_rhi(memory);
        let raw = self.checked(self.raw.create_buffer(&raw_descriptor))?;
        Ok(Buffer::new(
            raw,
            self.raw.clone(),
            descriptor.size,
            raw_descriptor.usage,
        ))
    }

    pub fn create_buffer_init(
        &self,
        descriptor: &BufferInitDescriptor<'_>,
    ) -> Result<Buffer, GpuError> {
        let size = u64::try_from(descriptor.contents.len())
            .map_err(|_| GpuError::Command("buffer contents exceed u64::MAX".to_string()))?
            .max(4);
        let contents = descriptor.contents;
        let descriptor = BufferDescriptor {
            label: descriptor.label,
            size,
            usage: descriptor.usage | acacia_rhi::BufferUsages::COPY_DST,
        };
        let buffer =
            self.create_buffer_with_memory(&descriptor, Some(MemoryIntent::CpuWriteOnce))?;
        if !contents.is_empty() {
            self.write_buffer(&buffer, 0, contents)?;
        }
        Ok(buffer)
    }

    pub fn create_texture(&self, descriptor: &TextureDescriptor<'_>) -> Result<Texture, GpuError> {
        self.create_texture_with_memory(descriptor, MemoryIntent::GpuOnly)
    }

    pub fn create_texture_with_memory(
        &self,
        descriptor: &TextureDescriptor<'_>,
        memory: MemoryIntent,
    ) -> Result<Texture, GpuError> {
        let raw_descriptor = descriptor.to_rhi(memory);
        let raw = self.checked(self.raw.create_texture(&raw_descriptor))?;
        Ok(Texture::new(
            raw,
            self.raw.clone(),
            descriptor.size,
            descriptor.mip_level_count,
            descriptor.sample_count,
            descriptor.dimension,
            descriptor.format,
            descriptor.usage,
        ))
    }

    pub fn create_sampler(&self, descriptor: &SamplerDescriptor<'_>) -> Result<Sampler, GpuError> {
        let raw = self.checked(self.raw.create_sampler(&descriptor.to_rhi()))?;
        Ok(Sampler::new(raw, self.raw.clone()))
    }

    pub fn create_shader_module(
        &self,
        descriptor: &ShaderModuleDescriptor<'_>,
    ) -> Result<ShaderModule, GpuError> {
        let mut artifact = descriptor
            .package
            .artifact(self.backend.id)
            .cloned()
            .ok_or_else(|| {
                GpuError::ShaderCompilation(format!(
                    "shader package has no artifact for linked backend '{}'",
                    self.backend.name
                ))
            })?;
        if descriptor.label.is_some() {
            artifact.label = descriptor.label.map(str::to_string);
        }
        let raw = self.checked(self.raw.create_shader(&artifact))?;
        let entries = descriptor
            .package
            .entries()
            .iter()
            .map(|entry| ((entry.stage, entry.name.clone()), entry.id))
            .collect::<BTreeMap<_, _>>();
        let overrides = descriptor
            .package
            .overrides()
            .iter()
            .map(|value| (value.name.clone(), (value.id, value.ty)))
            .collect::<BTreeMap<_, _>>();
        Ok(ShaderModule::new(
            raw,
            self.raw.clone(),
            entries,
            overrides,
            (
                artifact.package_digest,
                artifact.artifact_digest,
                artifact.interface_digest,
            ),
        ))
    }

    pub fn create_bind_group_layout(
        &self,
        descriptor: &BindGroupLayoutDescriptor<'_>,
    ) -> Result<BindGroupLayout, GpuError> {
        self.pipelines.create_layout(self, descriptor)
    }

    pub fn create_bind_group(
        &self,
        descriptor: &BindGroupDescriptor<'_>,
    ) -> Result<BindGroup, GpuError> {
        let raw = self.checked(self.raw.create_bind_group(&descriptor.to_rhi()))?;
        Ok(BindGroup::new(
            raw,
            self.raw.clone(),
            descriptor.layout.clone(),
            descriptor.retained_resources(),
        ))
    }

    pub fn create_pipeline_layout(
        &self,
        descriptor: &PipelineLayoutDescriptor<'_>,
    ) -> Result<PipelineLayout, GpuError> {
        descriptor.build().map_err(GpuError::Command)
    }

    pub fn create_render_pipeline(
        &self,
        descriptor: &RenderPipelineDescriptor<'_>,
    ) -> Result<RenderPipeline, GpuError> {
        self.pipelines.initialize(|| {
            crate::pipeline_cache::RenderPipelineRequest::new(descriptor)?.resolve(self)
        })
    }

    pub fn create_compute_pipeline(
        &self,
        descriptor: &ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipeline, GpuError> {
        self.pipelines
            .initialize(|| self.pipelines.resolve_compute(self, descriptor))
    }

    pub fn create_query_set(
        &self,
        descriptor: &QuerySetDescriptor<'_>,
    ) -> Result<QuerySet, GpuError> {
        let descriptor = acacia_rhi::QuerySetDescriptor {
            label: descriptor.label.map(str::to_string),
            ty: descriptor.ty,
            count: descriptor.count,
        };
        let raw = self.checked(self.raw.create_query_set(&descriptor))?;
        Ok(QuerySet::new(raw, self.raw.clone()))
    }

    #[must_use]
    pub fn create_command_encoder(
        &self,
        descriptor: &CommandEncoderDescriptor<'_>,
    ) -> CommandEncoder {
        CommandEncoder::new(descriptor)
    }

    pub fn write_buffer(
        &self,
        buffer: &Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<SubmissionId, GpuError> {
        let packet = acacia_rhi::CommandPacket {
            label: Some("write buffer".to_string()),
            operations: vec![acacia_rhi::FrameOperation::Transfer(
                acacia_rhi::TransferPacket {
                    label: None,
                    commands: vec![acacia_rhi::TransferCommand::WriteBuffer {
                        buffer: buffer.raw(),
                        offset,
                        data: Cow::Borrowed(data),
                    }],
                },
            )],
        };
        self.submit_packet(packet)
    }

    pub fn write_texture(
        &self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: acacia_rhi::Extent3d,
    ) -> Result<SubmissionId, GpuError> {
        let packet = acacia_rhi::CommandPacket {
            label: Some("write texture".to_string()),
            operations: vec![acacia_rhi::FrameOperation::Transfer(
                acacia_rhi::TransferPacket {
                    label: None,
                    commands: vec![acacia_rhi::TransferCommand::WriteTexture {
                        destination: destination.to_rhi(),
                        layout: layout.to_rhi(),
                        size,
                        data: Cow::Borrowed(data),
                    }],
                },
            )],
        };
        self.submit_packet(packet)
    }

    pub fn submit(&self, commands: CommandBuffer) -> Result<SubmissionId, GpuError> {
        let (packet, resources) = commands.into_parts();
        let present_frames = self.take_surface_presentations(std::slice::from_ref(&resources));
        let result = self.submit_submission_with_present(
            acacia_rhi::OrderedSubmission {
                label: packet.label.clone(),
                packets: vec![packet],
            },
            &present_frames,
        );
        drop(resources);
        result
    }

    pub fn submit_ordered(
        &self,
        command_buffers: impl IntoIterator<Item = CommandBuffer>,
    ) -> Result<SubmissionId, GpuError> {
        let mut packets = Vec::new();
        let mut resources = Vec::new();
        for command_buffer in command_buffers {
            let (packet, packet_resources) = command_buffer.into_parts();
            packets.push(packet);
            resources.push(packet_resources);
        }
        let present_frames = self.take_surface_presentations(&resources);
        let result = self.submit_submission_with_present(
            acacia_rhi::OrderedSubmission {
                label: Some("ordered command packets".to_string()),
                packets,
            },
            &present_frames,
        );
        drop(resources);
        result
    }

    pub fn poll(&self) -> Result<SubmissionProgress, GpuError> {
        #[cfg(test)]
        POLL_CALLS.with(|calls| calls.set(calls.get() + 1));
        let progress = self.checked(self.raw.poll(PollMode::Poll))?;
        self.completion.record(progress.latest_completed);
        Ok(progress)
    }

    /// Blocks until `submission` has completed.
    pub fn wait_for(&self, submission: SubmissionId) -> Result<SubmissionProgress, GpuError> {
        let progress = self.checked(self.raw.poll(PollMode::WaitFor(submission)))?;
        self.completion.record(progress.latest_completed);
        Ok(progress)
    }

    pub fn poll_wait(&self) -> Result<SubmissionProgress, GpuError> {
        let latest = *self.latest_submission.lock().unwrap();
        match latest {
            Some(submission) => self.wait_for(submission),
            None => self.poll(),
        }
    }

    pub fn poll_and_destroy(&self) -> Result<SubmissionProgress, GpuError> {
        self.poll_wait()
    }

    #[must_use]
    pub fn supports_timestamp_queries(&self) -> bool {
        self.features().contains(GraphicsFeatures::TIMESTAMP_QUERY)
    }

    #[must_use]
    pub fn supports_multiview(&self) -> bool {
        self.features().contains(GraphicsFeatures::MULTIVIEW)
    }

    #[must_use]
    pub fn supports_f16(&self) -> bool {
        self.features().contains(GraphicsFeatures::SHADER_F16)
    }

    #[must_use]
    pub fn supports_multi_draw_indirect(&self) -> bool {
        self.features()
            .contains(GraphicsFeatures::MULTI_DRAW_INDIRECT)
    }

    #[must_use]
    pub fn supports_cube_array_shadows(&self) -> bool {
        self.features()
            .contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES | GraphicsFeatures::COMPARISON_SAMPLERS)
    }

    #[must_use]
    pub fn supports_multi_draw_indirect_count(&self) -> bool {
        self.features()
            .contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT)
    }

    #[must_use]
    pub fn max_multiview_view_count(&self) -> u32 {
        self.limits().max_multiview_view_count
    }

    #[must_use]
    pub fn min_uniform_buffer_offset_alignment(&self) -> u32 {
        self.limits().min_uniform_buffer_offset_alignment
    }

    #[must_use]
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    pub(crate) fn raw_device(&self) -> &Arc<dyn RhiDevice> {
        &self.raw
    }

    pub(crate) fn surface_presentation_registry(&self) -> SurfacePresentationRegistry {
        self.surface_presentations.clone()
    }

    fn take_surface_presentations(
        &self,
        resources: &[CommandResources],
    ) -> Vec<acacia_rhi::SurfaceFrameHandle> {
        let mut registry = self.surface_presentations.lock().unwrap();
        let mut matched = registry
            .iter()
            .filter_map(|(&texture, &frame)| {
                resources
                    .iter()
                    .any(|resources| resources.references_texture(texture))
                    .then_some((texture, frame))
            })
            .collect::<Vec<_>>();
        matched.sort_unstable_by_key(|(_, frame)| frame.to_bits());
        for (texture, _) in &matched {
            registry.remove(texture);
        }
        matched.into_iter().map(|(_, frame)| frame).collect()
    }

    fn submit_packet(
        &self,
        packet: acacia_rhi::CommandPacket<'_>,
    ) -> Result<SubmissionId, GpuError> {
        let label = packet.label.clone();
        self.submit_submission(acacia_rhi::OrderedSubmission {
            label,
            packets: vec![packet],
        })
    }

    fn submit_submission(
        &self,
        submission: acacia_rhi::OrderedSubmission<'_>,
    ) -> Result<SubmissionId, GpuError> {
        let submission = self.checked(self.raw.submit(submission))?;
        let mut latest = self.latest_submission.lock().unwrap();
        if latest.is_none_or(|current| submission > current) {
            *latest = Some(submission);
        }
        Ok(submission)
    }

    fn submit_submission_with_present(
        &self,
        submission: acacia_rhi::OrderedSubmission<'_>,
        surface_frames: &[acacia_rhi::SurfaceFrameHandle],
    ) -> Result<SubmissionId, GpuError> {
        let submission = self.checked(self.raw.submit_with_present(submission, surface_frames))?;
        let mut latest = self.latest_submission.lock().unwrap();
        if latest.is_none_or(|current| submission > current) {
            *latest = Some(submission);
        }
        Ok(submission)
    }

    pub(crate) fn checked<T>(&self, result: acacia_rhi::RhiResult<T>) -> Result<T, GpuError> {
        if matches!(result, Err(acacia_rhi::RhiError::DeviceLost { .. })) {
            self.device_lost.store(true, Ordering::Release);
        }
        result.map_err(GpuError::from)
    }
}

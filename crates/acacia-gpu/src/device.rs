use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;
#[cfg(any(feature = "editor-backend", test))]
use acacia_rhi::RhiBackendFactory;
use acacia_rhi::{
    AdapterInfo, BufferReadback, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits,
    MemoryIntent, PollMode, RhiDevice, SharedSurfaceTarget, SubmissionId, SubmissionProgress,
    TextureFormat, TextureFormatCapabilities, WindowSurfaceTarget,
};

use crate::api::{
    BindGroup, BindGroupDescriptor, BindGroupLayout, BindGroupLayoutDescriptor, Buffer,
    BufferDescriptor, BufferInitDescriptor, BufferUsages, CommandBuffer, CommandEncoder,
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

#[derive(Clone)]
pub struct GpuDevice {
    raw: Arc<dyn RhiDevice>,
    adapter: Arc<AdapterInfo>,
    backend: LinkedBackend,
    diagnostics: Arc<SelectionDiagnostics>,
    latest_submission: Arc<Mutex<Option<SubmissionId>>>,
    device_lost: Arc<AtomicBool>,
    surface_presentations: SurfacePresentationRegistry,
}

impl Resource for GpuDevice {}

impl GpuDevice {
    pub fn new(compatible_surface: Option<SharedSurfaceTarget>) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async(compatible_surface))
    }

    pub async fn new_async(
        compatible_surface: Option<SharedSurfaceTarget>,
    ) -> Result<Self, GpuError> {
        Self::new_async_with_config(compatible_surface, &GraphicsConfig::default()).await
    }

    pub fn new_with_config(config: &GraphicsConfig) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async_with_config(None, config))
    }

    pub async fn new_async_with_config(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
    ) -> Result<Self, GpuError> {
        let backend = BackendProvider::linked()?;
        Self::new_async_with_backend(compatible_surface, config, &backend).await
    }

    #[cfg(any(feature = "editor-backend", test))]
    pub fn new_with_backend_factory(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async_with_backend_factory(
            compatible_surface,
            config,
            name,
            factory,
        ))
    }

    #[cfg(any(feature = "editor-backend", test))]
    pub async fn new_async_with_backend_factory(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        let backend = BackendProvider::new(name, factory)?;
        Self::new_async_with_backend(compatible_surface, config, &backend).await
    }

    pub(crate) async fn new_async_with_backend(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        backend: &BackendProvider,
    ) -> Result<Self, GpuError> {
        let selected = backend
            .select_and_open(
                compatible_surface,
                config.requirements.clone(),
                config.adapter,
            )
            .await?;
        Ok(Self::from_selected(selected))
    }

    pub async fn new_async_with_surface<T>(
        target: Arc<T>,
        width: u32,
        height: u32,
    ) -> Result<(Self, Surface), GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        Self::new_async_with_surface_config(target, width, height, &GraphicsConfig::default()).await
    }

    pub async fn new_async_with_surface_config<T>(
        target: Arc<T>,
        width: u32,
        height: u32,
        config: &GraphicsConfig,
    ) -> Result<(Self, Surface), GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        let target = SharedSurfaceTarget::new(target);
        let gpu = Self::new_async_with_config(Some(target.clone()), config).await?;
        let surface = Surface::from_target(
            &gpu,
            target,
            width,
            height,
            acacia_rhi::TextureUsages::empty(),
            SurfaceAlpha::Opaque,
        )?;
        Ok((gpu, surface))
    }

    fn from_selected(selected: SelectedDevice) -> Self {
        Self {
            raw: selected.opened.device,
            adapter: Arc::new(selected.opened.adapter),
            backend: selected.backend,
            diagnostics: Arc::new(selected.diagnostics),
            latest_submission: Arc::new(Mutex::new(None)),
            device_lost: Arc::new(AtomicBool::new(false)),
            surface_presentations: Arc::new(Mutex::new(HashMap::new())),
        }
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
        Ok(ShaderModule::new(raw, self.raw.clone(), entries, overrides))
    }

    pub fn create_bind_group_layout(
        &self,
        descriptor: &BindGroupLayoutDescriptor<'_>,
    ) -> Result<BindGroupLayout, GpuError> {
        let raw = self.checked(self.raw.create_bind_group_layout(&descriptor.to_rhi()))?;
        Ok(BindGroupLayout::new(raw, self.raw.clone()))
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
        let descriptor = descriptor.to_rhi().map_err(GpuError::Command)?;
        let raw = self.checked(self.raw.create_render_pipeline(&descriptor))?;
        Ok(RenderPipeline::new(raw, self.raw.clone()))
    }

    pub fn create_compute_pipeline(
        &self,
        descriptor: &ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipeline, GpuError> {
        let descriptor = descriptor.to_rhi().map_err(GpuError::Command)?;
        let raw = self.checked(self.raw.create_compute_pipeline(&descriptor))?;
        Ok(ComputePipeline::new(raw, self.raw.clone()))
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
                        data: data.to_vec(),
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
                        data: data.to_vec(),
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

    pub async fn read_buffer(
        &self,
        buffer: &Buffer,
        range: Range<u64>,
        after: Option<SubmissionId>,
    ) -> Result<Vec<u8>, GpuError> {
        if range.start > range.end || range.end > buffer.size() {
            return Err(GpuError::Command(format!(
                "buffer readback range {:?} exceeds the {}-byte buffer",
                range,
                buffer.size()
            )));
        }
        if range.is_empty() {
            return Ok(Vec::new());
        }
        if buffer.usage().contains(BufferUsages::MAP_READ) {
            let required = after
                .or(*self.latest_submission.lock().unwrap())
                .ok_or_else(|| {
                    GpuError::Command(
                        "mapped buffer readback requires submitted GPU work".to_string(),
                    )
                })?;
            let result = self
                .raw
                .read_buffer(BufferReadback {
                    buffer: buffer.raw(),
                    range,
                    after: required,
                })
                .await;
            return self.checked(result);
        }
        if !buffer.usage().contains(BufferUsages::COPY_SRC) {
            return Err(GpuError::Command(
                "buffer readback source lacks COPY_SRC usage or a MAP_READ submission dependency"
                    .to_string(),
            ));
        }
        if !range.start.is_multiple_of(4) {
            return Err(GpuError::Command(
                "buffer readback offset must be four-byte aligned".to_string(),
            ));
        }
        if let Some(required) = after {
            let latest = *self.latest_submission.lock().unwrap();
            if latest.is_none_or(|latest| latest.get() < required.get()) {
                return Err(GpuError::Command(format!(
                    "buffer readback dependency {} has not been submitted",
                    required.get()
                )));
            }
        }

        let requested_size = range.end - range.start;
        let copy_size = requested_size
            .checked_add(3)
            .map(|size| size & !3)
            .ok_or_else(|| GpuError::Command("buffer readback size overflows".to_string()))?;
        let copy_end = range
            .start
            .checked_add(copy_size)
            .ok_or_else(|| GpuError::Command("buffer readback range overflows".to_string()))?;
        if copy_end > buffer.size() {
            return Err(GpuError::Command(
                "unaligned buffer tail cannot be copied for readback".to_string(),
            ));
        }
        let staging = self.create_buffer(&BufferDescriptor {
            label: Some("buffer readback staging"),
            size: copy_size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        })?;
        let mut encoder = self.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("buffer readback copy"),
        });
        encoder.copy_buffer_to_buffer(buffer, range.start, &staging, 0, copy_size);
        let copy_submission = self.submit(encoder.finish())?;
        let result = self
            .raw
            .read_buffer(BufferReadback {
                buffer: staging.raw(),
                range: 0..copy_size,
                after: copy_submission,
            })
            .await;
        let mut data = self.checked(result)?;
        data.truncate(
            usize::try_from(requested_size)
                .map_err(|_| GpuError::Command("buffer readback size exceeds usize".to_string()))?,
        );
        Ok(data)
    }

    pub fn poll(&self) -> Result<SubmissionProgress, GpuError> {
        self.checked(self.raw.poll(PollMode::Poll))
    }

    pub fn poll_wait(&self) -> Result<SubmissionProgress, GpuError> {
        let latest = *self.latest_submission.lock().unwrap();
        match latest {
            Some(submission) => self.checked(self.raw.poll(PollMode::WaitFor(submission))),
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

    fn submit_packet(&self, packet: acacia_rhi::CommandPacket) -> Result<SubmissionId, GpuError> {
        let label = packet.label.clone();
        self.submit_submission(acacia_rhi::OrderedSubmission {
            label,
            packets: vec![packet],
        })
    }

    fn submit_submission(
        &self,
        submission: acacia_rhi::OrderedSubmission,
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
        submission: acacia_rhi::OrderedSubmission,
        surface_frames: &[acacia_rhi::SurfaceFrameHandle],
    ) -> Result<SubmissionId, GpuError> {
        let submission = self.checked(self.raw.submit_with_present(submission, surface_frames))?;
        let mut latest = self.latest_submission.lock().unwrap();
        if latest.is_none_or(|current| submission > current) {
            *latest = Some(submission);
        }
        Ok(submission)
    }

    fn checked<T>(&self, result: acacia_rhi::RhiResult<T>) -> Result<T, GpuError> {
        if matches!(result, Err(acacia_rhi::RhiError::DeviceLost { .. })) {
            self.device_lost.store(true, Ordering::Release);
        }
        result.map_err(GpuError::from)
    }
}

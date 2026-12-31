use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_core::SoftwareAdapterPolicy;
use acacia_rhi::*;

use super::gpu;

pub struct Fixture {
    pub gpu: gpu::GpuDevice,
    pub raw: Arc<TestDevice>,
}

#[derive(Debug, Clone)]
pub struct RecordedSubmission {
    pub id: SubmissionId,
    pub writes: Vec<(QuerySetHandle, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureCopyRecord {
    pub aspect: TextureAspect,
    pub width: u32,
    pub height: u32,
    pub offset: u64,
    pub bytes_per_row: Option<u32>,
    pub rows_per_image: Option<u32>,
}

struct TextureData {
    width: u32,
    bpp: usize,
    bytes: Vec<u8>,
}

fn format_bpp(format: TextureFormat) -> usize {
    match format {
        TextureFormat::R8Unorm => 1,
        TextureFormat::Rg8Unorm | TextureFormat::Rg16Float => 2,
        TextureFormat::Rgba16Float => 8,
        TextureFormat::Rgba32Float => 16,
        _ => 4,
    }
}

pub struct State {
    pub retired: HashSet<ObjectHandle>,
    pub queries: Vec<(QuerySetHandle, QuerySetDescriptor)>,
    pub destroyed: Vec<QuerySetHandle>,
    pub submissions: Vec<RecordedSubmission>,
    pub reads: Vec<TimestampReadback>,
    pub polls: Vec<PollMode>,
    pub buffer_reads: usize,
    /// The commands of every compute pass submitted, in submission order.
    pub compute: Vec<ComputeCommand>,
    pub buffer_usages: Vec<BufferUsages>,
    pub texture_copies: Vec<TextureCopyRecord>,
    pub map_bytes: Vec<u8>,
    pub hold_completion: bool,
    /// What the device answers a video decode query with; none panics.
    pub video_decode: Option<Fact<bool>>,
    /// What the device answers a surface query with; none panics on any
    /// surface call.
    pub surface: Option<SurfaceCapabilities>,
    /// Every configuration a surface was given, in order.
    pub surface_configurations: Vec<SurfaceConfiguration>,
    objects: u32,
    responses: BTreeMap<SubmissionId, VecDeque<RhiResult<Option<TimestampResults>>>>,
    buffers: HashMap<BufferHandle, Vec<u8>>,
    textures: HashMap<TextureHandle, TextureData>,
}

impl State {
    fn next_object(&mut self) -> u32 {
        self.objects += 1;
        self.objects
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Fixture {
    pub fn new() -> Self {
        Self::with_capabilities(
            GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            Fact::exact(2_000),
        )
    }

    pub fn with_capabilities(features: GraphicsFeatures, period: Fact<u64>) -> Self {
        Self::build(features, period, false, false, Vec::new(), GraphicsLimits::default())
    }

    /// A device whose adapter reports `limits`.
    pub fn with_limits(limits: GraphicsLimits) -> Self {
        Self::build(
            GraphicsFeatures::empty(),
            Fact::unavailable(),
            false,
            false,
            Vec::new(),
            limits,
        )
    }

    /// A device that also makes buffers, textures, views, shaders and bind
    /// groups, records the commands of each compute pass it is given, answers
    /// every buffer idle, and records each object it destroys as retired.
    pub fn with_resources() -> Self {
        Self::with_formats(Vec::new())
    }

    /// [`Self::with_resources`], additionally storing buffer and texture bytes
    /// in host memory so writes, copies and readback maps round-trip actual
    /// bytes and fail on destroyed handles.
    pub fn with_memory() -> Self {
        Self::build(
            GraphicsFeatures::empty(),
            Fact::unavailable(),
            true,
            true,
            Vec::new(),
            GraphicsLimits::default(),
        )
    }

    /// [`Self::with_resources`], with surfaces that report `capabilities`
    /// and record each configuration they are given.
    pub fn with_surface(capabilities: SurfaceCapabilities) -> Self {
        let fixture = Self::with_resources();
        fixture.raw.state().surface = Some(capabilities);
        fixture
    }

    /// [`Self::with_resources`], with an adapter that reports `formats` and
    /// no other texture format.
    pub fn with_formats(formats: Vec<TextureFormatCapabilities>) -> Self {
        Self::build(
            GraphicsFeatures::empty(),
            Fact::unavailable(),
            true,
            false,
            formats,
            GraphicsLimits::default(),
        )
    }

    fn build(
        features: GraphicsFeatures,
        period: Fact<u64>,
        resources: bool,
        memory: bool,
        formats: Vec<TextureFormatCapabilities>,
        limits: GraphicsLimits,
    ) -> Self {
        let raw = Arc::new(TestDevice {
            resources,
            memory,
            adapter: AdapterInfo {
                backend: BackendId::new(0x74657374).unwrap(),
                backend_adapter_index: 0,
                name: "graphics unit-test device".into(),
                vendor_id: None,
                device_id: None,
                driver: None,
                physical_device_id: None,
                device_class: DeviceClass::Software,
                address_space: Fact::exact(AddressSpace::Unknown),
                power_class: Fact::unavailable(),
                removable: Fact::unavailable(),
                headless: Fact::exact(true),
                queues: Vec::new(),
                memory_heaps: Vec::new(),
                capabilities: GraphicsCapabilities {
                    features,
                    limits,
                    formats,
                    timestamp_period_picoseconds: period,
                },
            },
            state: Mutex::new(State {
                retired: HashSet::new(),
                queries: Vec::new(),
                destroyed: Vec::new(),
                submissions: Vec::new(),
                reads: Vec::new(),
                polls: Vec::new(),
                buffer_reads: 0,
                compute: Vec::new(),
                buffer_usages: Vec::new(),
                texture_copies: Vec::new(),
                map_bytes: Vec::new(),
                hold_completion: false,
                video_decode: None,
                surface: None,
                surface_configurations: Vec::new(),
                objects: 0,
                responses: BTreeMap::new(),
                buffers: HashMap::new(),
                textures: HashMap::new(),
            }),
        });
        let mut config = gpu::GraphicsConfig::default();
        config.adapter.software = SoftwareAdapterPolicy::Require;
        let gpu = gpu::GpuDevice::new_with_backend_factory(
            None,
            &config,
            "graphics-mock",
            Arc::new(Factory(Arc::clone(&raw))),
        )
        .expect("mock backend must initialize without probing native adapters");
        Self { gpu, raw }
    }

    pub fn submit(&self, pool: &gpu::TimestampQueryPool, count: u32) -> SubmissionId {
        let mut encoder = self.gpu.create_command_encoder(&gpu::api::CommandEncoderDescriptor {
            label: Some("mock timestamp frame"),
        });
        for index in 0..count {
            pool.write_timestamp(&mut encoder, index);
        }
        self.gpu.submit(encoder.finish()).unwrap()
    }

    pub fn assert_no_blocking_calls(&self) {
        let state = self.raw.state();
        assert!(state.polls.iter().all(|mode| matches!(mode, PollMode::Poll)));
        assert_eq!(
            state.buffer_reads, 0,
            "timestamp collection must not read general GPU buffers"
        );
    }
}

pub struct TestDevice {
    adapter: AdapterInfo,
    resources: bool,
    memory: bool,
    state: Mutex<State>,
}

impl TestDevice {
    fn require_live(&self, object: ObjectHandle) -> RhiResult<()> {
        if self.state().retired.contains(&object) {
            Err(RhiError::InvalidHandle {
                kind: object.kind(),
                bits: object.bits(),
            })
        } else {
            Ok(())
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn respond(&self, submission: SubmissionId, response: RhiResult<Option<TimestampResults>>) {
        self.state()
            .responses
            .entry(submission)
            .or_default()
            .push_back(response);
    }

    pub fn writes(&self, submission: SubmissionId) -> Vec<(QuerySetHandle, u32)> {
        self.state()
            .submissions
            .iter()
            .find(|s| s.id == submission)
            .unwrap()
            .writes
            .clone()
    }
}

struct Factory(Arc<TestDevice>);

impl RhiBackendFactory for Factory {
    fn backend_id(&self) -> BackendId {
        self.0.adapter.backend
    }

    fn enumerate_adapters(&self, _: Option<SharedSurfaceTarget>) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async { Ok(vec![self.0.adapter.clone()]) })
    }

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        assert_eq!(request.adapter_index, 0);
        Box::pin(async {
            Ok(OpenedDevice {
                adapter: self.0.adapter.clone(),
                device: self.0.clone(),
            })
        })
    }
}

impl RhiDevice for TestDevice {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }
    fn adapter_info(&self) -> &AdapterInfo {
        &self.adapter
    }
    fn video_decode_profile_support(&self, _: VideoDecodeProfile) -> RhiResult<Fact<bool>> {
        if let Some(answer) = self.state().video_decode {
            return Ok(answer);
        }
        if self.memory {
            return Ok(Fact::exact(false));
        }
        panic!("unexpected video query")
    }

    fn create_query_set(&self, descriptor: &QuerySetDescriptor) -> RhiResult<QuerySetHandle> {
        assert_eq!(descriptor.ty, QueryType::Timestamp);
        assert!(descriptor.count > 0);
        let mut state = self.state();
        let handle = QuerySetHandle::from_parts(state.queries.len() as u32, 1).unwrap();
        state.queries.push((handle, descriptor.clone()));
        Ok(handle)
    }

    fn destroy(&self, object: ObjectHandle) -> RhiResult<()> {
        // Do not panic during unwinding if a different mock assertion poisoned the lock.
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        match object {
            ObjectHandle::QuerySet(handle) => state.destroyed.push(handle),
            ObjectHandle::Shader(_)
            | ObjectHandle::BindGroupLayout(_)
            | ObjectHandle::RenderPipeline(_)
            | ObjectHandle::ComputePipeline(_) => {
                state.retired.insert(object);
            }
            _ if self.resources => {
                if self.memory {
                    match object {
                        ObjectHandle::Buffer(handle) => {
                            state.buffers.remove(&handle);
                        }
                        ObjectHandle::Texture(handle) => {
                            state.textures.remove(&handle);
                        }
                        _ => {}
                    }
                }
                state.retired.insert(object);
            }
            _ => panic!("unexpected destruction: {object:?}"),
        }
        Ok(())
    }

    fn submit(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        let mut state = self.state();
        let id = SubmissionId::new(state.submissions.len() as u64 + 1).unwrap();
        let mut writes = Vec::new();
        for packet in submission.packets {
            for operation in packet.operations {
                let packet = match operation {
                    FrameOperation::Transfer(packet) => packet,
                    FrameOperation::Compute(pass) if self.resources => {
                        state.compute.extend(pass.commands);
                        continue;
                    }
                    _ => panic!("unexpected non-timestamp pass"),
                };
                for command in packet.commands {
                    match command {
                        TransferCommand::WriteTimestamp { query_set, query_index } => {
                            assert!(
                                !state.destroyed.contains(&query_set),
                                "query set was destroyed before submission"
                            );
                            let descriptor = &state.queries.iter().find(|(handle, _)| *handle == query_set).unwrap().1;
                            assert!(query_index < descriptor.count);
                            writes.push((query_set, query_index));
                        }
                        TransferCommand::CopyTextureToBuffer {
                            source,
                            destination,
                            size,
                        } if self.resources => {
                            if self.memory {
                                let Some((bpp, src_stride, src_bytes)) = state
                                    .textures
                                    .get(&source.texture)
                                    .map(|tex| (tex.bpp, (tex.width as usize) * tex.bpp, tex.bytes.clone()))
                                else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Texture(source.texture).kind(),
                                        bits: ObjectHandle::Texture(source.texture).bits(),
                                    });
                                };
                                let Some(dst) = state.buffers.get_mut(&destination.buffer) else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Buffer(destination.buffer).kind(),
                                        bits: ObjectHandle::Buffer(destination.buffer).bits(),
                                    });
                                };
                                let row_bytes = (size.width as usize) * bpp;
                                let dst_stride = destination.layout.bytes_per_row.map_or(row_bytes, |v| v as usize);
                                let base = destination.layout.offset as usize;
                                for row in 0..size.height as usize {
                                    let src = &src_bytes[row * src_stride..row * src_stride + row_bytes];
                                    let out = &mut dst[base + row * dst_stride..base + row * dst_stride + row_bytes];
                                    out.copy_from_slice(src);
                                }
                            }
                            state.texture_copies.push(TextureCopyRecord {
                                aspect: source.aspect,
                                width: size.width,
                                height: size.height,
                                offset: destination.layout.offset,
                                bytes_per_row: destination.layout.bytes_per_row,
                                rows_per_image: destination.layout.rows_per_image,
                            });
                        }
                        TransferCommand::WriteBuffer { buffer, offset, data } if self.resources => {
                            if self.memory {
                                let Some(dst) = state.buffers.get_mut(&buffer) else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Buffer(buffer).kind(),
                                        bits: ObjectHandle::Buffer(buffer).bits(),
                                    });
                                };
                                let start = offset as usize;
                                dst[start..start + data.len()].copy_from_slice(&data);
                            }
                        }
                        TransferCommand::WriteTexture {
                            destination,
                            layout,
                            size,
                            data,
                        } if self.resources => {
                            if self.memory {
                                let Some(tex) = state.textures.get_mut(&destination.texture) else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Texture(destination.texture).kind(),
                                        bits: ObjectHandle::Texture(destination.texture).bits(),
                                    });
                                };
                                let row_bytes = (size.width as usize) * tex.bpp;
                                let src_stride = layout.bytes_per_row.map_or(row_bytes, |v| v as usize);
                                let dst_stride = (tex.width as usize) * tex.bpp;
                                let base = layout.offset as usize;
                                for row in 0..size.height as usize {
                                    let src = &data[base + row * src_stride..base + row * src_stride + row_bytes];
                                    let dst = &mut tex.bytes[row * dst_stride..row * dst_stride + row_bytes];
                                    dst.copy_from_slice(src);
                                }
                            }
                        }
                        TransferCommand::CopyBufferToBuffer {
                            source,
                            source_offset,
                            destination,
                            destination_offset,
                            size,
                        } if self.resources => {
                            if self.memory {
                                let Some(bytes) = state.buffers.get(&source).map(|src| {
                                    let start = source_offset as usize;
                                    src[start..start + size as usize].to_vec()
                                }) else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Buffer(source).kind(),
                                        bits: ObjectHandle::Buffer(source).bits(),
                                    });
                                };
                                let Some(dst) = state.buffers.get_mut(&destination) else {
                                    return Err(RhiError::InvalidHandle {
                                        kind: ObjectHandle::Buffer(destination).kind(),
                                        bits: ObjectHandle::Buffer(destination).bits(),
                                    });
                                };
                                let start = destination_offset as usize;
                                dst[start..start + bytes.len()].copy_from_slice(&bytes);
                            }
                        }
                        _ => panic!("unexpected transfer command"),
                    }
                }
            }
        }
        state.submissions.push(RecordedSubmission { id, writes });
        Ok(id)
    }

    fn read_timestamps(&self, request: &TimestampReadback) -> RhiResult<Option<TimestampResults>> {
        let mut state = self.state();
        state.reads.push(request.clone());
        assert!(
            !state.destroyed.contains(&request.query_set),
            "pending query storage was released"
        );
        let descriptor = &state
            .queries
            .iter()
            .find(|(handle, _)| *handle == request.query_set)
            .unwrap()
            .1;
        request.validate(descriptor, state.submissions.last().map(|s| s.id))?;
        state
            .responses
            .get_mut(&request.after)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Ok(None))
    }

    fn poll(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        let mut state = self.state();
        state.polls.push(mode);
        let latest_submitted = state.submissions.last().map(|s| s.id);
        if self.resources {
            return Ok(SubmissionProgress {
                latest_submitted,
                latest_completed: (!state.hold_completion).then_some(latest_submitted).flatten(),
            });
        }
        assert!(
            matches!(mode, PollMode::Poll),
            "timestamp collection attempted a GPU wait"
        );
        Ok(SubmissionProgress {
            latest_submitted,
            latest_completed: None,
        })
    }

    fn map_buffer<'a>(&'a self, readback: BufferReadback, mut visit: BufferVisit<'a>) -> RhiFuture<'a, RhiResult<()>> {
        if self.memory {
            let bytes = {
                let state = self.state();
                let Some(buf) = state.buffers.get(&readback.buffer) else {
                    return Box::pin(async move {
                        Err(RhiError::InvalidHandle {
                            kind: ObjectHandle::Buffer(readback.buffer).kind(),
                            bits: ObjectHandle::Buffer(readback.buffer).bits(),
                        })
                    });
                };
                buf[readback.range.start as usize..readback.range.end as usize].to_vec()
            };
            visit(&bytes);
            return Box::pin(async { Ok(()) });
        }
        if self.resources {
            let bytes = {
                let state = self.state();
                let start = readback.range.start as usize;
                let end = readback.range.end as usize;
                state.map_bytes[start..end].to_vec()
            };
            visit(&bytes);
            return Box::pin(async { Ok(()) });
        }
        self.state().buffer_reads += 1;
        panic!("timestamp collection attempted general buffer readback")
    }

    fn transfer_statistics(&self) -> TransferStatistics {
        TransferStatistics::default()
    }

    fn buffer_idle(&self, _: BufferHandle) -> RhiResult<bool> {
        assert!(self.resources, "timestamp collection asked whether a buffer is idle");
        Ok(true)
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle> {
        assert!(self.resources, "unexpected buffer allocation");
        let mut state = self.state();
        state.buffer_usages.push(descriptor.usage);
        let handle = BufferHandle::from_parts(state.next_object(), 1).unwrap();
        if self.memory {
            state.buffers.insert(handle, vec![0; descriptor.size as usize]);
        }
        Ok(handle)
    }
    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle> {
        assert!(self.resources, "unexpected texture allocation");
        let mut state = self.state();
        let handle = TextureHandle::from_parts(state.next_object(), 1).unwrap();
        if self.memory {
            let bpp = format_bpp(descriptor.format);
            let size = (descriptor.size.width as usize) * (descriptor.size.height as usize) * bpp;
            state.textures.insert(
                handle,
                TextureData {
                    width: descriptor.size.width,
                    bpp,
                    bytes: vec![0; size],
                },
            );
        }
        Ok(handle)
    }
    fn create_texture_view(&self, _: TextureHandle, _: &TextureViewDescriptor) -> RhiResult<TextureViewHandle> {
        assert!(self.resources, "unexpected texture view");
        Ok(TextureViewHandle::from_parts(self.state().next_object(), 1).unwrap())
    }
    fn create_sampler(&self, _: &SamplerDescriptor) -> RhiResult<SamplerHandle> {
        if self.memory {
            return Ok(SamplerHandle::from_parts(self.state().next_object(), 1).unwrap());
        }
        panic!("unexpected sampler")
    }
    fn create_shader(&self, _: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        assert!(self.resources, "unexpected shader");
        Ok(ShaderHandle::from_parts(self.state().next_object(), 1).unwrap())
    }
    fn create_bind_group_layout(&self, _: &BindGroupLayoutDescriptor) -> RhiResult<BindGroupLayoutHandle> {
        Ok(BindGroupLayoutHandle::from_parts(0, 1).unwrap())
    }
    fn create_bind_group(&self, _: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        assert!(self.resources, "unexpected bind group");
        Ok(BindGroupHandle::from_parts(self.state().next_object(), 1).unwrap())
    }
    fn create_render_pipeline(&self, descriptor: &RenderPipelineDescriptor) -> RhiResult<RenderPipelineHandle> {
        self.require_live(ObjectHandle::Shader(descriptor.vertex.shader))?;
        if let Some(fragment) = &descriptor.fragment {
            self.require_live(ObjectHandle::Shader(fragment.shader))?;
        }
        for &layout in &descriptor.bind_group_layouts {
            self.require_live(ObjectHandle::BindGroupLayout(layout))?;
        }
        Ok(RenderPipelineHandle::from_parts(0, 1).unwrap())
    }
    fn create_compute_pipeline(&self, descriptor: &ComputePipelineDescriptor) -> RhiResult<ComputePipelineHandle> {
        self.require_live(ObjectHandle::Shader(descriptor.shader))?;
        for &layout in &descriptor.bind_group_layouts {
            self.require_live(ObjectHandle::BindGroupLayout(layout))?;
        }
        Ok(ComputePipelineHandle::from_parts(0, 1).unwrap())
    }
    fn create_surface(&self, _: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        panic!("unexpected surface")
    }
    fn surface_capabilities(&self, _: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        Ok(self.state().surface.clone().expect("unexpected surface query"))
    }
    fn configure_surface(&self, _: SurfaceHandle, configuration: &SurfaceConfiguration) -> RhiResult<()> {
        let mut state = self.state();
        assert!(state.surface.is_some(), "unexpected surface config");
        state.surface_configurations.push(configuration.clone());
        Ok(())
    }
    fn acquire_surface_frame(
        &self,
        _: SurfaceHandle,
        _: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>> {
        panic!("unexpected surface frame")
    }
    fn present_surface_frame(&self, _: SurfaceFrame) -> RhiResult<()> {
        panic!("unexpected present")
    }
    fn discard_surface_frame(&self, _: SurfaceFrame) -> RhiResult<()> {
        panic!("unexpected discard")
    }
}

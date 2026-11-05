use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use acacia_rhi::*;
use objc2_foundation::NSString;
use objc2_metal::{MTLCopyAllDevices, MTLDevice};

use crate::{
    MetalBindingMap, MetalBufferBindingRequirement, MetalEntryPointExtension,
    macos::{capabilities::adapter_info, device::MetalDevice, resources::NativeShader},
};

const SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
vertex float4 timestamp_vertex(uint index [[vertex_id]]) {
    const float2 positions[] = { float2(-1, -1), float2(3, -1), float2(-1, 3) };
    return float4(positions[index], 0, 1);
}
fragment float4 timestamp_fragment() { return float4(0.2, 0.4, 0.6, 1); }
kernel void timestamp_compute(device atomic_uint* value [[buffer(0)]]) {
    atomic_fetch_add_explicit(value, 1u, memory_order_relaxed);
}
"#;

pub(super) fn open_device() -> Option<MetalDevice> {
    let native = MTLCopyAllDevices()
        .iter()
        .next()
        .expect("a native Metal device");
    let info = adapter_info(0, &native);
    let queue = native.newCommandQueue().expect("native command queue");
    let device = MetalDevice::new(native, queue, info);
    let Some(support) = &device.timestamps else {
        assert_ne!(
            std::env::var("ACACIA_REQUIRE_GPU").as_deref(),
            Ok("1"),
            "native Metal timestamp support is required for this test run: {:?}",
            device.timestamp_rejection
        );
        assert!(
            !device
                .info
                .capabilities
                .features
                .intersects(crate::macos::timestamps::TIMESTAMP_FEATURES)
        );
        assert!(
            device
                .create_timestamp_queries(&QuerySetDescriptor {
                    label: None,
                    ty: QueryType::Timestamp,
                    count: 1,
                })
                .is_err()
        );
        return None;
    };
    assert!(matches!(
        device.info.capabilities.timestamp_period_picoseconds,
        Fact::Inferred(_)
    ));
    eprintln!(
        "timestamp calibration: mode={:?}, period_ps={}, spread_ppm={}, minimum_cpu_ns={}, minimum_gpu_ticks={}",
        support.mode,
        support.calibration.period_picoseconds,
        support.calibration.spread_ppm,
        support.calibration.minimum_cpu_span_ns,
        support.calibration.minimum_gpu_span
    );
    Some(device)
}

fn entry(stage: ShaderStage, id: u32, name: &str) -> ShaderAbiEntry<MetalEntryPointExtension> {
    let compute = stage == ShaderStage::Compute;
    ShaderAbiEntry {
        id: ShaderEntryPointId::new(1, u64::from(id)).unwrap(),
        stage,
        emitted_symbol: name.into(),
        extension: MetalEntryPointExtension {
            logical_entry_point: name.into(),
            workgroup_size: compute.then_some([1, 1, 1]),
            workgroup_memory_size: 0,
            threadgroup_memory_lengths: Vec::new(),
            immediate_data_size: None,
            sizes_buffer_slot: None,
            immediates_buffer_slot: None,
            bindings: if compute {
                vec![MetalBindingMap {
                    group: 0,
                    binding: 0,
                    buffer: Some(0),
                    texture: None,
                    sampler: None,
                }]
            } else {
                Vec::new()
            },
            sized_bindings: Vec::new(),
            buffer_binding_requirements: if compute {
                vec![MetalBufferBindingRequirement {
                    group: 0,
                    binding: 0,
                    minimum_size: 4,
                }]
            } else {
                Vec::new()
            },
            function_constant_ids: Vec::new(),
            baked_constants: Vec::new(),
        },
    }
}

pub(super) fn pipelines(
    device: &MetalDevice,
    value: BufferHandle,
) -> (RenderPipelineHandle, ComputePipelineHandle, BindGroupHandle) {
    let library = device
        .native
        .newLibraryWithSource_options_error(&NSString::from_str(SOURCE), None)
        .expect("compile the small native timestamp work fixture");
    let shader = device.shaders.lock().insert(NativeShader {
        library,
        entry_points: Arc::from(vec![
            entry(ShaderStage::Vertex, 1, "timestamp_vertex"),
            entry(ShaderStage::Fragment, 2, "timestamp_fragment"),
            entry(ShaderStage::Compute, 3, "timestamp_compute"),
        ]),
    });
    let render = device
        .create_render_pipeline_impl(&RenderPipelineDescriptor {
            label: Some("timestamp render work".into()),
            bind_group_layouts: Vec::new(),
            immediate_data_size: 0,
            vertex: VertexState {
                shader,
                entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
                buffers: Vec::new(),
                constants: Vec::new(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            fragment: Some(FragmentState {
                shader,
                entry_point: ShaderEntryPointId::new(1, 2).unwrap(),
                constants: Vec::new(),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout_impl(&BindGroupLayoutDescriptor {
            label: None,
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                count: None,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: Some(4),
                },
            }],
        })
        .unwrap();
    let compute = device
        .create_compute_pipeline_impl(&ComputePipelineDescriptor {
            label: Some("timestamp compute work".into()),
            bind_group_layouts: vec![layout],
            immediate_data_size: 0,
            shader,
            entry_point: ShaderEntryPointId::new(1, 3).unwrap(),
            constants: Vec::new(),
        })
        .unwrap();
    let group = device
        .create_bind_group_impl(&BindGroupDescriptor {
            label: None,
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: value,
                    offset: 0,
                    size: Some(4),
                }),
            }],
        })
        .unwrap();
    (render, compute, group)
}

pub(super) fn transfer(commands: Vec<TransferCommand<'static>>) -> FrameOperation<'static> {
    FrameOperation::Transfer(TransferPacket {
        label: None,
        commands,
    })
}

pub(super) fn submit(
    device: &MetalDevice,
    operations: Vec<FrameOperation<'static>>,
) -> SubmissionId {
    submit_packets(device, vec![operations])
}

pub(super) fn submit_packets(
    device: &MetalDevice,
    packets: Vec<Vec<FrameOperation<'static>>>,
) -> SubmissionId {
    device
        .submit(OrderedSubmission {
            label: None,
            packets: packets
                .into_iter()
                .map(|operations| CommandPacket {
                    label: None,
                    operations,
                })
                .collect(),
        })
        .unwrap()
}

pub(super) fn query(device: &MetalDevice, count: u32) -> QuerySetHandle {
    device
        .create_query_set(&QuerySetDescriptor {
            label: Some("native timestamp test".into()),
            ty: QueryType::Timestamp,
            count,
        })
        .unwrap()
}

pub(super) fn write(query_set: QuerySetHandle, query_index: u32) -> TransferCommand<'static> {
    TransferCommand::WriteTimestamp {
        query_set,
        query_index,
    }
}

pub(super) fn resolve_buffer(device: &MetalDevice) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: None,
            size: 512,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap()
}

pub(super) fn resolve(
    query_set: QuerySetHandle,
    first_query: u32,
    query_count: u32,
    destination: BufferHandle,
    destination_offset: u64,
) -> TransferCommand<'static> {
    TransferCommand::ResolveQuerySet {
        query_set,
        first_query,
        query_count,
        destination,
        destination_offset,
    }
}

pub(super) fn initialize(buffer: BufferHandle) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset: 0,
        data: vec![0xA5; 512].into(),
    }
}

pub(super) fn read_completed(
    device: &MetalDevice,
    query_set: QuerySetHandle,
    count: u32,
    after: SubmissionId,
) -> TimestampResults {
    let request = TimestampReadback {
        query_set,
        range: 0..count,
        after,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(values) = device.read_timestamps(&request).unwrap() {
            return values;
        }
        assert!(
            Instant::now() < deadline,
            "native timestamp readback did not complete"
        );
        std::thread::yield_now();
    }
}

pub(super) fn read_buffer(
    device: &MetalDevice,
    buffer: BufferHandle,
    range: std::ops::Range<u64>,
    after: SubmissionId,
) -> Vec<u8> {
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(result) = Future::poll(future.as_mut(), &mut context) else {
        panic!("native readback is ready after its submission completed");
    };
    result.unwrap()
}

pub(super) fn assert_samples(values: &TimestampResults, count: usize) {
    assert_eq!(values.valid_bits, None);
    assert_eq!(values.values.len(), count);
    assert!(
        values
            .values
            .iter()
            .all(|value| *value > 0 && *value != u64::MAX)
    );
}

pub(super) fn assert_raw_resolve(
    device: &MetalDevice,
    buffer: BufferHandle,
    after: SubmissionId,
    expected: &[u64],
    occlusion: bool,
) {
    let bytes = read_buffer(device, buffer, 0..256 + expected.len() as u64 * 8, after);
    let prefix = if occlusion {
        assert!(u64::from_ne_bytes(bytes[..8].try_into().unwrap()) > 0);
        8
    } else {
        0
    };
    assert!(bytes[prefix..256].iter().all(|value| *value == 0xA5));
    assert_eq!(
        crate::macos::timestamps::decode_results(&bytes[256..], expected.len()).unwrap(),
        expected
    );
}

pub(super) struct Work {
    pub query: QuerySetHandle,
    pub occlusion: QuerySetHandle,
    pub value: BufferHandle,
    pub resolved: BufferHandle,
    view: TextureViewHandle,
    render: RenderPipelineHandle,
    compute: ComputePipelineHandle,
    group: BindGroupHandle,
}

impl Work {
    pub fn new(device: &MetalDevice, count: u32) -> Self {
        let query = query(device, count);
        let occlusion = device
            .create_query_set(&QuerySetDescriptor {
                label: None,
                ty: QueryType::Occlusion,
                count: 1,
            })
            .unwrap();
        let value = device
            .create_buffer(&BufferDescriptor {
                label: None,
                size: 4,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
                memory: MemoryIntent::GpuOnly,
            })
            .unwrap();
        let resolved = resolve_buffer(device);
        let (render, compute, group) = pipelines(device, value);
        let texture = device
            .create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: 16,
                    height: 16,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::RENDER_ATTACHMENT,
                memory: MemoryIntent::GpuOnly,
                view_formats: Vec::new(),
            })
            .unwrap();
        let view = device
            .create_texture_view(texture, &TextureViewDescriptor::default())
            .unwrap();
        Self {
            query,
            occlusion,
            value,
            resolved,
            view,
            render,
            compute,
            group,
        }
    }

    pub fn initialization(&self) -> Vec<TransferCommand<'static>> {
        vec![
            TransferCommand::ClearBuffer {
                buffer: self.value,
                offset: 0,
                size: None,
            },
            initialize(self.resolved),
        ]
    }

    pub fn render(&self, timestamp_writes: Option<TimestampWrites>) -> FrameOperation<'static> {
        FrameOperation::Render(RenderPassPacket {
            descriptor: RenderPassDescriptor {
                label: None,
                color_attachments: vec![Some(ColorAttachment {
                    view: self.view,
                    resolve_target: None,
                    ops: AttachmentOps {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: Some(self.occlusion),
                multiview_mask: None,
                timestamp_writes,
            },
            commands: vec![
                RenderCommand::SetPipeline(self.render),
                RenderCommand::BeginOcclusionQuery(0),
                RenderCommand::Draw {
                    vertices: 0..3,
                    instances: 0..1,
                },
                RenderCommand::EndOcclusionQuery,
            ],
        })
    }

    pub fn compute(&self, timestamp_writes: Option<TimestampWrites>) -> FrameOperation<'static> {
        FrameOperation::Compute(ComputePassPacket {
            label: None,
            timestamp_writes,
            commands: vec![
                ComputeCommand::SetPipeline(self.compute),
                ComputeCommand::SetBindGroup {
                    index: 0,
                    bind_group: self.group,
                    dynamic_offsets: Vec::new(),
                },
                ComputeCommand::DispatchWorkgroups([64, 1, 1]),
            ],
        })
    }

    pub fn assert_compute(&self, device: &MetalDevice, after: SubmissionId) {
        let bytes = read_buffer(device, self.value, 0..4, after);
        assert_eq!(u32::from_ne_bytes(bytes.try_into().unwrap()), 64);
    }
}

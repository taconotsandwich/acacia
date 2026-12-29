use std::{
    future::Future,
    pin::pin,
    sync::{Arc, OnceLock},
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

use acacia_rhi::{
    AdapterInfo, AdapterRequest, ArtifactFormatId, BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindGroupLifetime, BindingResource, BindingType, BufferBinding, BufferBindingType,
    BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, ComputeCommand, ComputePassPacket,
    ComputePipelineDescriptor, DeviceClass, DeviceDescriptor, FrameOperation, GraphicsFeatures,
    GraphicsLimitRequirements, GraphicsLimits, GraphicsRequirements, MemoryIntent, ObjectHandle, OpenedDevice,
    OrderedSubmission, RhiBackendFactory, RhiDevice, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage, ShaderStages, TransferCommand, TransferPacket,
};

use crate::{WgpuBackendAbi, WgpuBackendFactory, encode_wgpu_backend_abi, graphics_api};

/// The backend factory every test opens its adapters through: one wgpu
/// instance for the whole test process.
///
/// The first adapter enumeration on a new Vulkan instance makes the loader
/// unload every driver that exposes no physical device. That unload does not
/// exclude device calls on other live instances: wgpu names objects through
/// `vkSetDebugUtilsObjectNameEXT`, whose loader terminator walks the drivers of
/// every instance, so it faulted on a driver that another test's fresh instance
/// was unloading. With one instance the loader drops those drivers once, while
/// no test can hold a device yet, and no instance is destroyed mid-run.
pub(crate) fn test_factory() -> &'static WgpuBackendFactory {
    static FACTORY: OnceLock<WgpuBackendFactory> = OnceLock::new();
    FACTORY.get_or_init(WgpuBackendFactory::new)
}

pub(crate) fn reserve_native_device() -> Option<std::sync::MutexGuard<'static, ()>> {
    // Concurrent fresh Metal devices can exhaust native resources and leave
    // timestamp submissions with command-buffer OOM errors. Hold this fixture
    // reservation through device destruction, including loss and shutdown tests.
    static METAL_DEVICES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    cfg!(target_os = "macos").then(|| METAL_DEVICES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

const COMPUTE_SOURCE: &str = r#"
@group(0) @binding(0)
var<storage, read_write> data: array<u32>;

@compute @workgroup_size(4)
fn transform(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < 8u {
        let slot = id.x + 1u;
        data[slot] = data[slot] * 3u + id.x + 7u;
    }
}
"#;

const INTERFACE_DIGEST: [u8; 32] = [0x31; 32];
const ENTRY_POINT: ShaderEntryPointId = match ShaderEntryPointId::new(0x4750_554f, 1) {
    Some(id) => id,
    None => panic!("nonzero shader entry-point identity"),
};
const COMPUTE_WORDS: [u32; 10] = [0xc011_0001, 3, 5, 8, 13, 21, 34, 55, 89, 0xc011_0002];
const STAGING_WORDS: [u32; 12] = [
    0x51a6_0001,
    0x51a6_0002,
    0xdead_0001,
    0xdead_0002,
    0xdead_0003,
    0xdead_0004,
    0xdead_0005,
    0xdead_0006,
    0xdead_0007,
    0xdead_0008,
    0x51a6_000b,
    0x51a6_000c,
];
const EXPECTED_WORDS: [u32; 12] = [
    0x51a6_0001,
    0x51a6_0002,
    16,
    23,
    33,
    49,
    74,
    114,
    178,
    281,
    0x51a6_000b,
    0x51a6_000c,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OracleFailure {
    output_word: usize,
    expected: u32,
    actual: u32,
}

#[test]
fn ordered_compute_copy_readback_matches_independent_oracle_and_negative_control() {
    let _device_reservation = reserve_native_device();
    let device = if gpu_is_required() {
        required_test_device()
    } else {
        let Some(device) = optional_test_device() else {
            return;
        };
        device
    };

    readback_retirement::qualify(&device);

    let complete = execute_data_path(&device, 2);
    assert_eq!(check_output(&complete), Ok(()));

    let under_dispatched = execute_data_path(&device, 1);
    assert_eq!(
        check_output(&under_dispatched),
        Err(OracleFailure {
            output_word: 6,
            expected: 74,
            actual: 21,
        })
    );
}

#[test]
fn compute_copy_oracle_rejects_layout_and_dispatch_mutations() {
    let mut wrong_copy_offset = EXPECTED_WORDS;
    wrong_copy_offset[2] = COMPUTE_WORDS[0];
    assert_eq!(
        check_output(&wrong_copy_offset),
        Err(OracleFailure {
            output_word: 2,
            expected: 16,
            actual: 0xc011_0001,
        })
    );

    let mut missing_second_workgroup = EXPECTED_WORDS;
    missing_second_workgroup[6..10].copy_from_slice(&COMPUTE_WORDS[5..9]);
    assert_eq!(
        check_output(&missing_second_workgroup),
        Err(OracleFailure {
            output_word: 6,
            expected: 74,
            actual: 21,
        })
    );
}

#[test]
fn buffers_are_never_reported_idle() {
    let _device_reservation = reserve_native_device();
    let device = if gpu_is_required() {
        required_test_device()
    } else {
        let Some(device) = optional_test_device() else {
            return;
        };
        device
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("untracked buffer".to_string()),
            size: 16,
            usage: BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuWriteOften,
        })
        .unwrap();
    assert!(!device.buffer_idle(buffer).unwrap());
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    assert!(device.buffer_idle(buffer).is_err());
}

/// A wgpu device names the API wgpu opened it on, one of the primary
/// backends the factory enumerates.
#[test]
fn a_wgpu_device_names_the_api_it_runs_on() {
    let _device_reservation = reserve_native_device();
    let device = if gpu_is_required() {
        required_test_device()
    } else {
        let Some(device) = optional_test_device() else {
            return;
        };
        device
    };
    let api = graphics_api(device.as_ref());
    assert!(matches!(api, Some("Vulkan" | "Metal" | "Direct3D 12")), "{api:?}");
}

/// A wgpu device opens at the limits its adapter reports, not at wgpu's
/// downlevel defaults, so the limits it reports are the hardware's own.
#[test]
fn a_wgpu_device_opens_at_its_adapters_limits() {
    let _device_reservation = reserve_native_device();
    let (advertised, opened) = match open_test_adapter() {
        Ok(opened) => opened,
        Err(error) if gpu_is_required() => panic!("required GPU unavailable: {error}"),
        Err(error) => {
            eprintln!("skip: GPU unavailable: {error}");
            return;
        }
    };
    let advertised = &advertised.capabilities.limits;
    let opened = &opened.adapter.capabilities.limits;
    assert_eq!(
        opened.max_storage_buffers_per_shader_stage,
        advertised.max_storage_buffers_per_shader_stage
    );
    assert_eq!(opened.max_color_attachments, advertised.max_color_attachments);
    // Multiview and immediate data open only with their features, which this
    // device does not enable; every other limit is the adapter's own.
    let expected = GraphicsLimits {
        max_multiview_view_count: opened.max_multiview_view_count,
        max_immediate_data_size: opened.max_immediate_data_size,
        ..advertised.clone()
    };
    assert_eq!(opened, &expected);
}

fn required_test_device() -> Arc<dyn RhiDevice> {
    open_test_device().unwrap_or_else(|error| panic!("required GPU unavailable: {error}"))
}

fn optional_test_device() -> Option<Arc<dyn RhiDevice>> {
    match open_test_device() {
        Ok(device) => Some(device),
        Err(error) => {
            eprintln!("skip: GPU unavailable: {error}");
            None
        }
    }
}

fn open_test_device() -> Result<Arc<dyn RhiDevice>, String> {
    open_test_adapter().map(|(_, opened)| opened.device)
}

/// Opens the test adapter, returning what enumeration advertised for it
/// beside the opened device.
fn open_test_adapter() -> Result<(AdapterInfo, OpenedDevice), String> {
    let requirements = data_path_requirements();
    let require_software = required_software_adapter();
    let factory = test_factory();
    let adapters =
        block_on(factory.enumerate_adapters(None)).map_err(|error| format!("adapter enumeration failed: {error}"))?;
    let adapter_index = adapters
        .iter()
        .position(|adapter| {
            (adapter.device_class == DeviceClass::Software) == require_software
                && requirements.is_satisfied_by(&adapter.capabilities)
        })
        .ok_or_else(|| {
            let expected = if require_software { "software" } else { "hardware" };
            let observed = adapters
                .iter()
                .map(|adapter| format!("{} ({:?})", adapter.name, adapter.device_class))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "no {expected} adapter satisfies the compute data-path \
                 requirements; observed adapters: [{}]",
                observed
            )
        })?;
    let advertised = adapters[adapter_index].clone();
    let adapter_index = u32::try_from(adapter_index).expect("wgpu adapter index exceeds the RHI index range");
    let opened = block_on(factory.open_device(AdapterRequest {
        adapter_index,
        compatible_surface: None,
        device: DeviceDescriptor {
            label: Some("ordered compute validation".to_string()),
            requirements,
            optional_features: GraphicsFeatures::empty(),
        },
    }))
    .map_err(|error| format!("opening adapter failed: {error}"))?;
    Ok((advertised, opened))
}

pub(crate) fn gpu_is_required() -> bool {
    match std::env::var_os("ACACIA_REQUIRE_GPU") {
        None => false,
        Some(value) if value == "0" => false,
        Some(value) if value == "1" => true,
        Some(value) => panic!("ACACIA_REQUIRE_GPU must be unset, '0', or '1', but was {value:?}"),
    }
}

pub(crate) fn required_software_adapter() -> bool {
    match std::env::var_os("ACACIA_GPU_TEST_ADAPTER") {
        None => false,
        Some(value) if value == "hardware" => false,
        Some(value) if value == "software" => true,
        Some(value) => panic!("ACACIA_GPU_TEST_ADAPTER must be unset, 'hardware', or 'software', but was {value:?}"),
    }
}

fn data_path_requirements() -> GraphicsRequirements {
    GraphicsRequirements {
        limits: GraphicsLimitRequirements {
            max_bind_groups: 1,
            max_bindings_per_bind_group: 1,
            max_storage_buffers_per_shader_stage: 1,
            max_storage_buffer_binding_size: bytes_len(&COMPUTE_WORDS),
            max_buffer_size: bytes_len(&STAGING_WORDS),
            max_compute_workgroup_size: [4, 1, 1],
            max_compute_invocations_per_workgroup: 4,
            max_compute_workgroups_per_dimension: 2,
            ..GraphicsLimitRequirements::default()
        },
        ..GraphicsRequirements::default()
    }
}

fn execute_data_path(device: &Arc<dyn RhiDevice>, workgroups: u32) -> Vec<u32> {
    let compute_buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("compute data with source guards".to_string()),
            size: bytes_len(&COMPUTE_WORDS),
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST | BufferUsages::STORAGE,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("create compute buffer");
    let staging_buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("readback data with destination guards".to_string()),
            size: bytes_len(&STAGING_WORDS),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("create readback buffer");
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("compute data layout".to_string()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: Some(bytes_len(&COMPUTE_WORDS)),
                },
                count: None,
            }],
        })
        .expect("create compute bind-group layout");
    let bind_group = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("compute data binding".to_string()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: compute_buffer,
                    offset: 0,
                    size: Some(bytes_len(&COMPUTE_WORDS)),
                }),
            }],
            lifetime: BindGroupLifetime::Transient,
        })
        .expect("create compute bind group");
    let shader = device
        .create_shader(&compute_shader_descriptor())
        .expect("create compute shader");
    let pipeline = device
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("ordered compute pipeline".to_string()),
            bind_group_layouts: vec![layout],
            immediate_data_size: 0,
            shader,
            entry_point: ENTRY_POINT,
            constants: Vec::new(),
        })
        .expect("create compute pipeline");
    let submission = device
        .submit(OrderedSubmission {
            label: Some("write, dispatch, offset copy".to_string()),
            packets: vec![CommandPacket {
                label: Some("ordered data path".to_string()),
                operations: vec![
                    FrameOperation::Transfer(TransferPacket {
                        label: Some("initialize guarded buffers".to_string()),
                        commands: vec![
                            TransferCommand::WriteBuffer {
                                buffer: compute_buffer,
                                offset: 0,
                                data: words_as_bytes(&COMPUTE_WORDS).into(),
                            },
                            TransferCommand::WriteBuffer {
                                buffer: staging_buffer,
                                offset: 0,
                                data: words_as_bytes(&STAGING_WORDS).into(),
                            },
                        ],
                    }),
                    FrameOperation::Compute(ComputePassPacket {
                        label: Some("transform requested lanes".to_string()),
                        timestamp_writes: None,
                        commands: vec![
                            ComputeCommand::SetPipeline(pipeline),
                            ComputeCommand::SetBindGroup {
                                index: 0,
                                bind_group,
                                dynamic_offsets: Vec::new(),
                            },
                            ComputeCommand::DispatchWorkgroups([workgroups, 1, 1]),
                        ],
                    }),
                    FrameOperation::Transfer(TransferPacket {
                        label: Some("copy transformed span between guards".to_string()),
                        commands: vec![TransferCommand::CopyBufferToBuffer {
                            source: compute_buffer,
                            source_offset: 4,
                            destination: staging_buffer,
                            destination_offset: 8,
                            size: 32,
                        }],
                    }),
                ],
            }],
        })
        .expect("submit ordered compute data path");
    let bytes = block_on(device.read_buffer(BufferReadback {
        buffer: staging_buffer,
        range: 0..bytes_len(&STAGING_WORDS),
        after: submission,
    }))
    .expect("read guarded staging buffer");
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&word| u32::from_le_bytes(word))
        .collect()
}

fn compute_shader_descriptor() -> ShaderDescriptor {
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest: INTERFACE_DIGEST,
            entry_points: vec![ShaderAbiEntry {
                id: ENTRY_POINT,
                stage: ShaderStage::Compute,
                emitted_symbol: "transform".to_string(),
                extension: (),
            }],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    ShaderDescriptor {
        label: Some("ordered compute shader".to_string()),
        package_digest: [0x11; 32],
        artifact_digest: [0x21; 32],
        interface_digest: INTERFACE_DIGEST,
        artifact: ShaderArtifact {
            backend: acacia_rhi::BackendId::WGPU,
            format: ArtifactFormatId::WGPU_WGSL,
            payload: COMPUTE_SOURCE.as_bytes().into(),
            backend_abi: encode_wgpu_backend_abi(&abi).expect("encode fixed test ABI").into(),
        },
    }
}

fn check_output(actual: &[u32]) -> Result<(), OracleFailure> {
    EXPECTED_WORDS
        .iter()
        .copied()
        .zip(actual.iter().copied())
        .enumerate()
        .find_map(|(output_word, (expected, actual))| {
            (actual != expected).then_some(OracleFailure {
                output_word,
                expected,
                actual,
            })
        })
        .map_or_else(
            || {
                if actual.len() == EXPECTED_WORDS.len() {
                    Ok(())
                } else {
                    Err(OracleFailure {
                        output_word: actual.len().min(EXPECTED_WORDS.len()),
                        expected: EXPECTED_WORDS.len() as u32,
                        actual: actual.len() as u32,
                    })
                }
            },
            Err,
        )
}

fn words_as_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

const fn bytes_len<const N: usize>(_: &[u32; N]) -> u64 {
    (N * std::mem::size_of::<u32>()) as u64
}

pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

struct ThreadWake(Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

mod readback_retirement;

pub(crate) fn noop_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        backend_options: wgpu::BackendOptions {
            noop: wgpu::NoopBackendOptions {
                enable: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

pub(crate) fn noop_adapter_and_device() -> (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    let instance = noop_instance();
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("noop backend provides an adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & wgpu::Features::PIPELINE_CACHE,
        ..Default::default()
    }))
    .expect("noop adapter opens a device");
    (instance, adapter, device, queue)
}

pub(crate) fn noop_wgpu_device() -> crate::device::WgpuDevice {
    let (instance, adapter, device, queue) = noop_adapter_and_device();
    let info = crate::capabilities::adapter_info(&adapter, 0, true, Some((device.features(), device.limits())));
    crate::device::WgpuDevice::new(instance, adapter, device, queue, info)
}

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLayoutHandle, PipelineConstant,
    PipelineConstantValue, ShaderEntryPointId,
};
use objc2_metal::MTLCopyAllDevices;
use objc2_metal::MTLFunctionConstantValues;

use crate::{macos::capabilities::adapter_info, MetalBindingMap, MetalSizedBinding};

use super::*;

/// Groups the baseline unlit material pipeline binds: camera, empty,
/// model, material and instance.
const BASELINE_MATERIAL_GROUPS: u32 = 5;

/// Group the bindless material path binds. The widest group index the
/// material stack asks a backend to accept.
const BINDLESS_GROUP: u32 = 6;

fn open_device() -> MetalDevice {
    let devices = MTLCopyAllDevices();
    let native = devices
        .iter()
        .next()
        .expect("this host exposes a Metal device");
    let info = adapter_info(0, &native);
    let queue = native
        .newCommandQueue()
        .expect("Metal allocated a command queue");
    MetalDevice::new(native, queue, info)
}

fn uniform_layouts(device: &MetalDevice, count: u32) -> Vec<BindGroupLayoutHandle> {
    (0..count)
        .map(|index| {
            device
                .create_bind_group_layout_impl(&BindGroupLayoutDescriptor {
                    label: Some(format!("group {index}")),
                    entries: vec![BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                })
                .expect("Metal accepted a single-uniform bind group layout")
        })
        .collect()
}

fn vertex_abi(bindings: Vec<MetalBindingMap>) -> ShaderAbiEntry<MetalEntryPointExtension> {
    let buffer_binding_requirements = bindings
        .iter()
        .filter(|mapping| mapping.buffer.is_some())
        .map(|mapping| crate::MetalBufferBindingRequirement {
            group: mapping.group,
            binding: mapping.binding,
            minimum_size: 16,
        })
        .collect();
    ShaderAbiEntry {
        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point ID"),
        stage: ShaderStage::Vertex,
        emitted_symbol: "vertex_main_0".to_string(),
        extension: MetalEntryPointExtension {
            logical_entry_point: "vertex_main".to_string(),
            workgroup_size: None,
            workgroup_memory_size: 0,
            threadgroup_memory_lengths: Vec::new(),
            immediate_data_size: None,
            sizes_buffer_slot: None,
            immediates_buffer_slot: None,
            bindings,
            sized_bindings: Vec::new(),
            buffer_binding_requirements,
            function_constant_ids: Vec::new(),
            baked_constants: Vec::new(),
        },
    }
}

#[test]
fn material_group_counts_are_accepted_by_a_real_device() {
    let device = open_device();
    let limit = device.info.capabilities.limits.max_bind_groups;
    assert!(
        limit > BINDLESS_GROUP,
        "the material stack binds group {BINDLESS_GROUP}, the device advertises {limit}"
    );

    let baseline = uniform_layouts(&device, BASELINE_MATERIAL_GROUPS);
    device
        .validate_abi_layouts(&baseline, &vertex_abi(Vec::new()), ShaderStages::VERTEX)
        .expect("the baseline material pipeline layout is accepted");

    let full = uniform_layouts(&device, limit);
    device
        .validate_abi_layouts(
            &full,
            &vertex_abi(vec![MetalBindingMap {
                group: limit - 1,
                binding: 0,
                buffer: Some(0),
                texture: None,
                sampler: None,
            }]),
            ShaderStages::VERTEX,
        )
        .expect("the widest advertised group resolves to a native slot");
}

#[test]
fn sized_arrays_the_entry_point_does_not_bind_need_no_layout_entry() {
    let device = open_device();
    let layout = device
        .create_bind_group_layout_impl(&BindGroupLayoutDescriptor {
            label: Some("second only".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
        .unwrap();
    // The translation unit sizes both arrays; this entry point binds only the second.
    let mut abi = vertex_abi(vec![MetalBindingMap {
        group: 0,
        binding: 1,
        buffer: Some(0),
        texture: None,
        sampler: None,
    }]);
    abi.stage = ShaderStage::Compute;
    abi.extension.sizes_buffer_slot = Some(1);
    abi.extension.sized_bindings = vec![
        MetalSizedBinding {
            group: 0,
            binding: 0,
        },
        MetalSizedBinding {
            group: 0,
            binding: 1,
        },
    ];
    device
        .validate_abi_layouts(&[layout], &abi, ShaderStages::COMPUTE)
        .expect("only the arrays the entry point binds need a storage binding");
}

#[test]
fn typed_specialization_preserves_half_bits() {
    let values = MTLFunctionConstantValues::new();
    set_function_constant(
        &values,
        PipelineConstant {
            id: 2,
            value: PipelineConstantValue::F16(0x3c00),
        },
    );
}

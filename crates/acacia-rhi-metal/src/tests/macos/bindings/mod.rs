use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferBinding, BufferBindingType, BufferDescriptor, BufferUsages,
    MemoryIntent, ShaderEntryPointId, ShaderStages,
};
use objc2_metal::{MTLCopyAllDevices, MTLDevice};

use crate::{
    MetalBindingMap, MetalSizedBinding,
    macos::{capabilities::adapter_info, device::MetalDevice},
};

use super::*;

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

#[test]
fn immediate_writes_preserve_unwritten_bytes() {
    let mut data = Vec::new();
    write_immediate_data(&mut data, 4, &[1, 2, 3, 4]);
    assert_eq!(data, [0, 0, 0, 0, 1, 2, 3, 4]);
}

#[test]
fn sizes_fill_the_members_of_arrays_the_entry_point_does_not_bind() {
    let device = open_device();
    let buffer = device
        .create_buffer_impl(&BufferDescriptor {
            label: Some("second array".into()),
            size: 64,
            usage: BufferUsages::STORAGE,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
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
    let group = device
        .create_bind_group_impl(&BindGroupDescriptor {
            label: Some("second only".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 1,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: None,
                }),
            }],
        })
        .unwrap();
    let group = device.bind_groups.lock().get(group).unwrap().clone();
    // The translation unit sizes both arrays; this entry point binds only the second.
    let abi = ShaderAbiEntry {
        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point ID"),
        stage: ShaderStage::Compute,
        emitted_symbol: "second_length_0".to_string(),
        extension: MetalEntryPointExtension {
            logical_entry_point: "second_length".to_string(),
            workgroup_size: Some([1, 1, 1]),
            workgroup_memory_size: 0,
            threadgroup_memory_lengths: Vec::new(),
            immediate_data_size: None,
            sizes_buffer_slot: Some(1),
            immediates_buffer_slot: None,
            bindings: vec![MetalBindingMap {
                group: 0,
                binding: 1,
                buffer: Some(0),
                texture: None,
                sampler: None,
            }],
            sized_bindings: vec![
                MetalSizedBinding {
                    group: 0,
                    binding: 0,
                },
                MetalSizedBinding {
                    group: 0,
                    binding: 1,
                },
            ],
            buffer_binding_requirements: Vec::new(),
            function_constant_ids: Vec::new(),
            baked_constants: Vec::new(),
        },
    };
    let sizes = sizes_data(&abi, &[Some(BoundGroup::new(group, &[]))]).unwrap();
    assert_eq!(sizes, [0, 64]);
}

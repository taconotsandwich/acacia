use std::sync::Arc;

use acacia_rhi::{
    BindGroupLayoutEntry, BufferDescriptor, BufferUsages, GraphicsFeatures, MemoryIntent,
    ObjectHandle, ObjectKind, RhiDevice,
};

use super::super::{
    device::{lock, VulkanDevice},
    instance::VulkanInstance,
};
use super::*;

#[test]
fn descriptor_types_and_pool_sizes_follow_logical_bindings() {
    let entries = [
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: None,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(4),
        },
        BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(2),
        },
    ];
    let sizes = descriptor_pool_sizes(&entries).unwrap();

    assert_eq!(
        descriptor_type(entries[0].ty),
        vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC
    );
    assert_eq!(sizes.len(), 2);
    assert!(sizes.iter().any(|size| {
        size.ty == vk::DescriptorType::SAMPLED_IMAGE && size.descriptor_count == 6
    }));
    assert_eq!(
        shader_stages(ShaderStages::VERTEX | ShaderStages::COMPUTE),
        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::COMPUTE
    );
}

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_bind_group_retains_a_destroyed_buffer() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    let device = VulkanDevice::new(
        Arc::clone(&instance),
        physical_device,
        adapter,
        GraphicsFeatures::empty(),
    )
    .expect("the Vulkan logical device is created");
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("binding buffer".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("binding layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    let group = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("binding group".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: Some(64),
                }),
            }],
        })
        .unwrap();

    assert_eq!(
        Arc::strong_count(lock(&device.buffers).get(buffer).unwrap()),
        2
    );
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    assert!(matches!(
        device.destroy(ObjectHandle::Buffer(buffer)),
        Err(RhiError::InvalidHandle {
            kind: ObjectKind::Buffer,
            ..
        })
    ));
    device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    device
        .destroy(ObjectHandle::BindGroupLayout(layout))
        .unwrap();
}

use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLifetime,
    BindingResource, BindingType, BufferBinding, BufferBindingType, BufferDescriptor, BufferUsages, MemoryIntent,
    ObjectHandle, RhiDevice as _, RhiError, ShaderStages,
};

#[test]
fn resolve_buffer_rejects_range_extending_past_buffer_end() {
    let device = crate::headless_tests::noop_wgpu_device();
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("short buffer".into()),
            size: 512,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
        .unwrap();
    let error = device
        .create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: Some(1024),
                }),
            }],
            lifetime: BindGroupLifetime::Transient,
        })
        .unwrap_err();
    assert!(matches!(
        error,
        RhiError::InvalidDescriptor {
            object: "bind group",
            ..
        }
    ));
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

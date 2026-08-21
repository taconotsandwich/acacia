use std::sync::Arc;

use acacia_rhi::{
    BufferDescriptor, BufferUsages, Extent3d, GraphicsFeatures, MemoryIntent, ObjectHandle,
    ObjectKind, RhiDevice, RhiError, SamplerDescriptor, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};

use super::super::{device::VulkanDevice, instance::VulkanInstance};
use super::should_retry_transient;

#[test]
fn transient_retry_preserves_device_loss() {
    assert!(!should_retry_transient(&RhiError::DeviceLost {
        reason: "lost".to_string(),
    }));
    assert!(should_retry_transient(&RhiError::ResourceExhausted {
        reason: "lazy allocation unavailable".to_string(),
    }));
}

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_resources_create_destroy_and_cascade_views() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    if !adapter.capabilities.formats.iter().any(|capabilities| {
        capabilities.format == TextureFormat::Rgba8Unorm
            && capabilities
                .allowed_usages
                .contains(TextureUsages::TEXTURE_BINDING)
    }) {
        return;
    }
    let device = VulkanDevice::new(
        Arc::clone(&instance),
        physical_device,
        adapter,
        GraphicsFeatures::empty(),
    )
    .expect("the Vulkan logical device is created");
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("live buffer".into()),
            size: 64,
            usage: BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("buffer creation succeeds");
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("live texture".into()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .expect("texture creation succeeds");
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .expect("texture-view creation succeeds");
    let sampler = device
        .create_sampler(&SamplerDescriptor::default())
        .expect("sampler creation succeeds");

    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    assert!(matches!(
        device.destroy(ObjectHandle::TextureView(view)),
        Err(RhiError::InvalidHandle {
            kind: ObjectKind::TextureView,
            ..
        })
    ));
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
}

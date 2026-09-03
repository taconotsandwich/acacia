use acacia_rhi::{
    BufferDescriptor, BufferUsages, Extent3d, GraphicsFeatures, MemoryIntent, ObjectHandle,
    ObjectKind, RhiDevice, RhiError, SamplerDescriptor, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};

use super::should_retry_transient;
use crate::vulkan::live_device::live_adapter;

#[test]
fn transient_retry_preserves_device_loss() {
    assert!(!should_retry_transient(&RhiError::DeviceLost {
        reason: "lost".to_string(),
    }));
    assert!(should_retry_transient(&RhiError::ResourceExhausted {
        reason: "lazy allocation unavailable".to_string(),
    }));
}

#[test]
fn live_resources_create_destroy_and_cascade_views() {
    let Some(live) = live_adapter() else {
        return;
    };
    if !live
        .adapter
        .capabilities
        .formats
        .iter()
        .any(|capabilities| {
            capabilities.format == TextureFormat::Rgba8Unorm
                && capabilities
                    .allowed_usages
                    .contains(TextureUsages::TEXTURE_BINDING)
        })
    {
        return;
    }
    let Some(device) = live.open(GraphicsFeatures::empty()) else {
        return;
    };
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

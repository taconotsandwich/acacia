
use acacia_rhi::{MemoryIntent, TextureAspect, TextureUsages};

use super::*;

#[test]
fn native_texture_view_metadata_projects_to_neutral_record() {
    let descriptor = Arc::new(TextureViewDescriptor {
        label: Some("array view".to_string()),
        format: None,
        dimension: Some(TextureViewDimension::D2Array),
        aspect: TextureAspect::All,
        base_mip_level: 2,
        mip_level_count: Some(3),
        base_array_layer: 4,
        array_layer_count: Some(5),
    });
    let texture_descriptor = TextureDescriptor {
        label: Some("texture".to_string()),
        size: Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 12,
        },
        mip_level_count: 6,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    };

    let resolved = project_texture_view(
        TextureHandle::PLACEHOLDER,
        descriptor.clone(),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2Array,
        3,
        5,
        &texture_descriptor,
    );

    assert!(Arc::ptr_eq(&resolved.descriptor, &descriptor));
    assert_eq!(resolved.texture, TextureHandle::PLACEHOLDER);
    assert_eq!(resolved.format, TextureFormat::Rgba8Unorm);
    assert_eq!(resolved.dimension, TextureViewDimension::D2Array);
    assert_eq!(resolved.aspect, TextureAspect::All);
    assert_eq!(
        resolved.range,
        TextureSubresourceRange {
            base_mip_level: 2,
            mip_level_count: 3,
            base_array_layer: 4,
            array_layer_count: 5,
        }
    );
    assert_eq!(
        resolved.extent,
        Extent3d {
            width: 16,
            height: 8,
            depth_or_array_layers: 5,
        }
    );
}

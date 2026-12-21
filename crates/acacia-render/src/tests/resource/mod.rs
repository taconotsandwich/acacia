use super::*;

#[test]
fn virtual_resource_id_equality() {
    let a = VirtualResourceId(0);
    let b = VirtualResourceId(0);
    let c = VirtualResourceId(1);
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn virtual_resource_id_hash() {
    use std::collections::HashSet;
    let mut set = HashSet::new();
    set.insert(VirtualResourceId(0));
    set.insert(VirtualResourceId(1));
    set.insert(VirtualResourceId(0));
    assert_eq!(set.len(), 2);
}

#[test]
fn resource_sizing_viewport_relative() {
    let sizing = ResourceSizing::ViewportRelative(0.5);
    match sizing {
        ResourceSizing::ViewportRelative(s) => assert!((s - 0.5).abs() < f32::EPSILON),
        _ => panic!("expected ViewportRelative"),
    }
}

#[test]
fn resource_sizing_fixed() {
    let sizing = ResourceSizing::Fixed {
        width: 2048,
        height: 2048,
    };
    match sizing {
        ResourceSizing::Fixed { width, height } => {
            assert_eq!(width, 2048);
            assert_eq!(height, 2048);
        }
        _ => panic!("expected Fixed"),
    }
}

#[test]
fn virtual_resource_desc_texture() {
    let desc = VirtualResourceDesc::Texture {
        format: TextureFormat::Rgba8Unorm,
        sizing: ResourceSizing::ViewportRelative(1.0),
        dimension: acacia_rhi::TextureDimension::D2,
        depth_or_array_layers: 1,
        mip_levels: 1,
        sample_count: None,
        default_clear_color: None,
    };
    match &desc {
        VirtualResourceDesc::Texture { format, .. } => {
            assert_eq!(*format, TextureFormat::Rgba8Unorm);
        }
        _ => panic!("expected Texture"),
    }
}

#[test]
fn virtual_resource_desc_buffer() {
    let desc = VirtualResourceDesc::Buffer {
        usage: BufferUsages::STORAGE,
        size: 1024,
    };
    match &desc {
        VirtualResourceDesc::Buffer { usage, size } => {
            assert!(usage.contains(BufferUsages::STORAGE));
            assert_eq!(*size, 1024);
        }
        _ => panic!("expected Buffer"),
    }
}

#[test]
fn virtual_resource_desc_imported() {
    let desc = VirtualResourceDesc::ImportedTexture {
        handle: GpuTextureId::PLACEHOLDER,
    };
    match &desc {
        VirtualResourceDesc::ImportedTexture { handle } => {
            assert_eq!(*handle, GpuTextureId::PLACEHOLDER);
        }
        _ => panic!("expected ImportedTexture"),
    }
}

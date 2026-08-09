use super::*;
use acacia_rhi::{
    Extent3d, Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits,
    TextureFormatCapabilities,
};

fn texture_capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: vec![TextureFormatCapabilities {
            format: TextureFormat::Rgba8Unorm,
            allowed_usages: TextureUsages::all(),
            features: TextureFormatFeatures::MULTISAMPLE_X4,
        }],
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn texture_descriptor() -> TextureDescriptor {
    TextureDescriptor {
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
        usage: TextureUsages::TEXTURE_BINDING,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

#[test]
fn d1_texture_regression_rejects_array_layers() {
    // Old wgpu rejected D1 array layers; old Metal accepted them up to
    // max_texture_array_layers.
    let capabilities = texture_capabilities();
    let mut descriptor = texture_descriptor();
    descriptor.dimension = TextureDimension::D1;
    descriptor.size.height = 1;
    descriptor.size.depth_or_array_layers = 2;

    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_err());

    descriptor.size.depth_or_array_layers = 1;
    descriptor.size.height = 2;
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_err());

    descriptor.size.height = 1;
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_ok());
}

#[test]
fn multisampled_texture_regression_uses_strict_portable_usage() {
    // Old wgpu required render-attachment usage and one layer but accepted copy usages;
    // old Metal rejected copy/storage usages but accepted arrays and non-render textures.
    let capabilities = texture_capabilities();
    let mut descriptor = texture_descriptor();
    descriptor.sample_count = 4;
    descriptor.usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;

    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_ok());

    for forbidden in [
        TextureUsages::COPY_SRC,
        TextureUsages::COPY_DST,
        TextureUsages::STORAGE_BINDING,
    ] {
        let mut invalid = descriptor.clone();
        invalid.usage |= forbidden;
        assert!(validate_texture_descriptor(&invalid, &capabilities).is_err());
    }

    let mut without_render_attachment = descriptor.clone();
    without_render_attachment.usage = TextureUsages::TEXTURE_BINDING;
    assert!(validate_texture_descriptor(&without_render_attachment, &capabilities).is_err());

    let mut array = descriptor.clone();
    array.size.depth_or_array_layers = 2;
    assert!(validate_texture_descriptor(&array, &capabilities).is_err());

    let mut multiple_mips = descriptor.clone();
    multiple_mips.mip_level_count = 2;
    assert!(validate_texture_descriptor(&multiple_mips, &capabilities).is_err());

    let mut d3 = descriptor;
    d3.dimension = TextureDimension::D3;
    assert!(validate_texture_descriptor(&d3, &capabilities).is_err());
}

#[test]
fn d3_texture_view_regression_has_no_array_layers() {
    // Old wgpu rejected explicit Some(1) and required None; old Metal accepted both
    // None and Some(1).
    let mut source = texture_descriptor();
    source.dimension = TextureDimension::D3;
    source.size.depth_or_array_layers = 8;
    let view = TextureViewDescriptor::default();

    assert!(validate_texture_view_descriptor(&source, &view).is_ok());
    assert_eq!(texture_view_layers(&source, &view), 1);

    let mut explicit_layer = view.clone();
    explicit_layer.array_layer_count = Some(1);
    assert!(validate_texture_view_descriptor(&source, &explicit_layer).is_err());

    let mut nonzero_base = view;
    nonzero_base.base_array_layer = 1;
    assert!(validate_texture_view_descriptor(&source, &nonzero_base).is_err());
}

#[test]
fn mapped_read_buffer_regression_requires_copy_dst_and_cpu_readback() {
    // Old wgpu enforced the usage subset but ignored intent; old Metal rejected only
    // GpuOnly intent and allowed any mapped usage combination.
    let descriptor = |usage, memory| BufferDescriptor {
        label: None,
        size: 16,
        usage,
        memory,
    };

    assert!(validate_buffer_descriptor(
        &descriptor(
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            MemoryIntent::CpuReadback,
        ),
        1024,
    )
    .is_ok());
    for invalid in [
        descriptor(BufferUsages::MAP_READ, MemoryIntent::CpuWriteOften),
        descriptor(
            BufferUsages::MAP_READ | BufferUsages::VERTEX,
            MemoryIntent::CpuReadback,
        ),
    ] {
        assert!(validate_buffer_descriptor(&invalid, 1024).is_err());
    }
}

#[test]
fn transient_attachment_buffer_regression_is_rejected() {
    // Old wgpu rejected this descriptor; old Metal accepted it as private storage.
    let descriptor = BufferDescriptor {
        label: None,
        size: 16,
        usage: BufferUsages::COPY_DST,
        memory: MemoryIntent::TransientAttachment,
    };

    assert!(validate_buffer_descriptor(&descriptor, 1024).is_err());
}

#[test]
fn cpu_visible_resources_use_managed_storage_only_for_separate_memory() {
    for intent in [
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
        MemoryIntent::CpuReadback,
    ] {
        assert_eq!(
            buffer_resource_options(intent, Some(AddressSpace::Unified)),
            MTLResourceOptions::StorageModeShared
        );
        assert_eq!(
            buffer_resource_options(intent, Some(AddressSpace::Separate)),
            MTLResourceOptions::StorageModeManaged
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Unified)),
            MTLStorageMode::Shared
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Separate)),
            MTLStorageMode::Managed
        );
        for uncertain in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
            assert_eq!(
                buffer_resource_options(intent, uncertain),
                MTLResourceOptions::StorageModeShared
            );
            assert_eq!(
                texture_storage_mode(intent, uncertain),
                MTLStorageMode::Shared
            );
        }
    }
}

#[test]
fn separate_memory_cpu_readback_stays_cpu_visible() {
    assert_ne!(
        buffer_resource_options(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
        MTLResourceOptions::StorageModePrivate
    );
    assert_ne!(
        texture_storage_mode(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
        MTLStorageMode::Private
    );
}

#[test]
fn uncertain_memory_topologies_choose_the_coherent_policy() {
    for address_space in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
        assert_eq!(
            buffer_resource_options(MemoryIntent::CpuReadback, address_space),
            MTLResourceOptions::StorageModeShared
        );
    }
}

#[test]
fn gpu_only_resources_remain_private_on_every_memory_topology() {
    assert_eq!(
        buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Unified)),
        MTLResourceOptions::StorageModePrivate
    );
    assert_eq!(
        buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Separate)),
        MTLResourceOptions::StorageModePrivate
    );
    for intent in [MemoryIntent::GpuOnly, MemoryIntent::TransientAttachment] {
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Unified)),
            MTLStorageMode::Private
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Separate)),
            MTLStorageMode::Private
        );
    }
}

use super::*;
use acacia_rhi::{
    Extent3d, Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits,
    TextureFormatCapabilities,
};

fn texture_capabilities() -> GraphicsCapabilities {
    capabilities_with(&[TextureFormat::Rgba8Unorm], GraphicsFeatures::empty())
}

fn capabilities_with(
    formats: &[TextureFormat],
    features: GraphicsFeatures,
) -> GraphicsCapabilities {
    GraphicsCapabilities {
        features,
        limits: GraphicsLimits::default(),
        formats: formats
            .iter()
            .copied()
            .map(|format| TextureFormatCapabilities {
                format,
                allowed_usages: TextureUsages::all(),
                features: TextureFormatFeatures::MULTISAMPLE_X4,
            })
            .collect(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn assert_limit(error: RhiError, name: &'static str, required: u64, supported: u64) {
    assert!(matches!(
        error,
        RhiError::LimitExceeded {
            name: actual_name,
            required: actual_required,
            supported: actual_supported,
        } if actual_name == name
            && actual_required == required
            && actual_supported == supported
    ));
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
fn oversized_buffer_regression_uses_limit_exceeded() {
    // Old wgpu result: LimitExceeded; old Metal result: InvalidDescriptor with a size-range reason.
    let mut capabilities = texture_capabilities();
    capabilities.limits.max_buffer_size = 8;
    let descriptor = BufferDescriptor {
        label: None,
        size: 9,
        usage: BufferUsages::COPY_DST,
        memory: MemoryIntent::GpuOnly,
    };
    assert_limit(
        validate_buffer_descriptor(&descriptor, &capabilities).unwrap_err(),
        "max_buffer_size",
        9,
        8,
    );
}

#[test]
fn texture_extent_limit_regression_uses_typed_errors() {
    // Old wgpu result: a generic InvalidDescriptor; old Metal result: a dimension-specific
    // InvalidDescriptor. The shared result is a LimitExceeded naming the declared limit.
    let mut capabilities = texture_capabilities();

    capabilities.limits.max_texture_dimension_1d = 8;
    let mut d1 = texture_descriptor();
    d1.dimension = TextureDimension::D1;
    d1.size.height = 1;
    d1.size.width = 9;
    assert_limit(
        validate_texture_descriptor(&d1, &capabilities).unwrap_err(),
        "max_texture_dimension_1d",
        9,
        8,
    );

    capabilities.limits.max_texture_dimension_1d =
        GraphicsLimits::default().max_texture_dimension_1d;
    capabilities.limits.max_texture_dimension_2d = 8;
    let mut d2 = texture_descriptor();
    d2.size.width = 9;
    d2.size.height = 8;
    assert_limit(
        validate_texture_descriptor(&d2, &capabilities).unwrap_err(),
        "max_texture_dimension_2d",
        9,
        8,
    );

    capabilities.limits.max_texture_dimension_2d =
        GraphicsLimits::default().max_texture_dimension_2d;
    capabilities.limits.max_texture_array_layers = 1;
    let mut array = texture_descriptor();
    array.size.depth_or_array_layers = 2;
    assert_limit(
        validate_texture_descriptor(&array, &capabilities).unwrap_err(),
        "max_texture_array_layers",
        2,
        1,
    );

    capabilities.limits.max_texture_array_layers =
        GraphicsLimits::default().max_texture_array_layers;
    capabilities.limits.max_texture_dimension_3d = 8;
    let mut d3 = texture_descriptor();
    d3.dimension = TextureDimension::D3;
    d3.size.width = 8;
    d3.size.height = 8;
    d3.size.depth_or_array_layers = 9;
    assert_limit(
        validate_texture_descriptor(&d3, &capabilities).unwrap_err(),
        "max_texture_dimension_3d",
        9,
        8,
    );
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
fn texture_block_extent_regression_uses_portable_format_facts() {
    // Old wgpu result: InvalidDescriptor; old Metal result: Ok.
    let capabilities = capabilities_with(&[TextureFormat::Bc1RgbaUnorm], GraphicsFeatures::empty());
    let mut descriptor = texture_descriptor();
    descriptor.size.width = 6;
    descriptor.format = TextureFormat::Bc1RgbaUnorm;
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_err());
}

#[test]
fn compressed_texture_regression_uses_portable_dimension_rules() {
    // Old wgpu result: D1 failed block alignment and D3 failed the portable sliced-3D rule; old
    // Metal result: both failed a Metal-specific D2-only rule.
    let capabilities = capabilities_with(&[TextureFormat::Bc1RgbaUnorm], GraphicsFeatures::empty());
    let mut d1 = texture_descriptor();
    d1.dimension = TextureDimension::D1;
    d1.size.height = 1;
    d1.format = TextureFormat::Bc1RgbaUnorm;
    assert!(matches!(
        validate_texture_descriptor(&d1, &capabilities),
        Err(RhiError::InvalidDescriptor { reason, .. })
            if reason == "texture dimensions do not satisfy the format block-size requirements"
    ));

    let mut d3 = texture_descriptor();
    d3.dimension = TextureDimension::D3;
    d3.size.depth_or_array_layers = 16;
    d3.format = TextureFormat::Bc1RgbaUnorm;
    assert!(matches!(
        validate_texture_descriptor(&d3, &capabilities),
        Err(RhiError::InvalidDescriptor { reason, .. })
            if reason == "compressed 3D textures require sliced-3D features outside the RHI contract"
    ));
}

#[test]
fn texture_view_formats_regression_require_unique_supported_opposites() {
    // Old wgpu result: base, duplicate, and unreported same-family formats were accepted; old
    // Metal result: those were rejected, and compressed linear/sRGB counterparts were rejected.
    let capabilities = capabilities_with(
        &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb],
        GraphicsFeatures::empty(),
    );
    let mut descriptor = texture_descriptor();
    descriptor.view_formats = vec![TextureFormat::Rgba8UnormSrgb];
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_ok());

    let mut base = descriptor.clone();
    base.view_formats = vec![TextureFormat::Rgba8Unorm];
    assert!(validate_texture_descriptor(&base, &capabilities).is_err());

    let mut duplicate = descriptor.clone();
    duplicate.view_formats.push(TextureFormat::Rgba8UnormSrgb);
    assert!(validate_texture_descriptor(&duplicate, &capabilities).is_err());
    assert!(validate_texture_descriptor(&descriptor, &texture_capabilities()).is_err());

    let compressed_capabilities = capabilities_with(
        &[TextureFormat::Bc1RgbaUnorm, TextureFormat::Bc1RgbaUnormSrgb],
        GraphicsFeatures::empty(),
    );
    descriptor.format = TextureFormat::Bc1RgbaUnorm;
    descriptor.view_formats = vec![TextureFormat::Bc1RgbaUnormSrgb];
    assert!(validate_texture_descriptor(&descriptor, &compressed_capabilities).is_ok());
}

#[test]
fn d3_texture_view_regression_has_no_array_layers() {
    // Old wgpu rejected explicit Some(1) and required None; old Metal accepted both
    // None and Some(1).
    let mut source = texture_descriptor();
    source.dimension = TextureDimension::D3;
    source.size.depth_or_array_layers = 8;
    let view = TextureViewDescriptor::default();

    assert!(validate_texture_view(&view, &source).is_ok());
    assert_eq!(texture_view_layers(&source, &view), 1);

    let mut explicit_layer = view.clone();
    explicit_layer.array_layer_count = Some(1);
    assert!(validate_texture_view(&explicit_layer, &source).is_err());

    let mut nonzero_base = view;
    nonzero_base.base_array_layer = 1;
    assert!(validate_texture_view(&nonzero_base, &source).is_err());
}

#[test]
fn d1_texture_view_regression_requires_zero_base_layer_explicitly() {
    // Old wgpu result: InvalidDescriptor; old Metal result: Ok for an invalid two-layer D1 source.
    let mut texture = texture_descriptor();
    texture.dimension = TextureDimension::D1;
    texture.size.height = 1;
    texture.size.depth_or_array_layers = 2;
    let view = TextureViewDescriptor {
        base_array_layer: 1,
        array_layer_count: Some(1),
        dimension: Some(TextureViewDimension::D1),
        ..TextureViewDescriptor::default()
    };
    assert!(validate_texture_view(&view, &texture).is_err());
}

#[test]
fn d3_texture_view_regression_applies_upper_bound_arithmetic() {
    // Old wgpu result: InvalidDescriptor; old Metal result: Ok for an invalid zero-depth source.
    let mut texture = texture_descriptor();
    texture.dimension = TextureDimension::D3;
    texture.size.depth_or_array_layers = 0;
    assert!(validate_texture_view(&TextureViewDescriptor::default(), &texture).is_err());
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
    let capabilities = texture_capabilities();

    assert!(validate_buffer_descriptor(
        &descriptor(
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            MemoryIntent::CpuReadback,
        ),
        &capabilities,
    )
    .is_ok());
    for invalid in [
        descriptor(BufferUsages::MAP_READ, MemoryIntent::CpuWriteOften),
        descriptor(
            BufferUsages::MAP_READ | BufferUsages::VERTEX,
            MemoryIntent::CpuReadback,
        ),
    ] {
        assert!(validate_buffer_descriptor(&invalid, &capabilities).is_err());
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

    assert!(validate_buffer_descriptor(&descriptor, &texture_capabilities()).is_err());
}

#[test]
fn anisotropic_sampler_regression_requires_linear_filters() {
    // Old wgpu result: InvalidDescriptor; old Metal result: Ok.
    let capabilities = capabilities_with(&[], GraphicsFeatures::empty());
    let mut descriptor = SamplerDescriptor {
        max_anisotropy: 2,
        ..SamplerDescriptor::default()
    };
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_err());

    descriptor.mag_filter = FilterMode::Linear;
    descriptor.min_filter = FilterMode::Linear;
    descriptor.mipmap_filter = MipmapFilterMode::Linear;
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_ok());
}

#[test]
fn sampler_border_coherence_regression_is_shared() {
    // Old wgpu result: Ok; old Metal result: InvalidDescriptor.
    let capabilities = capabilities_with(
        &[],
        GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER
            | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
    );
    let mut descriptor = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        ..SamplerDescriptor::default()
    };
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_err());

    descriptor.address_mode_u = AddressMode::ClampToEdge;
    descriptor.border_color = Some(SamplerBorderColor::OpaqueBlack);
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_err());
}

#[test]
fn sampler_clamp_to_border_feature_regression_is_shared() {
    // Old wgpu result: RequiredFeatureMissing; old Metal result: Ok.
    let descriptor = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        border_color: Some(SamplerBorderColor::OpaqueBlack),
        ..SamplerDescriptor::default()
    };
    assert!(matches!(
        validate_sampler_descriptor(
            &descriptor,
            &capabilities_with(&[], GraphicsFeatures::empty())
        ),
        Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_BORDER"
        })
    ));
}

#[test]
fn sampler_zero_border_feature_regression_is_shared() {
    // Old wgpu result: RequiredFeatureMissing; old Metal result: Ok.
    let descriptor = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        border_color: Some(SamplerBorderColor::Zero),
        ..SamplerDescriptor::default()
    };
    assert!(matches!(
        validate_sampler_descriptor(
            &descriptor,
            &capabilities_with(&[], GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER)
        ),
        Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_ZERO"
        })
    ));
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

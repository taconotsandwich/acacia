use acacia_rhi::{
    AddressMode, BufferDescriptor, BufferUsages, Extent3d, Fact, FilterMode, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, MemoryIntent, MipmapFilterMode, RhiError, SamplerBorderColor,
    SamplerDescriptor, TextureDescriptor, TextureDimension, TextureFormat,
    TextureFormatCapabilities, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};

use super::{
    validate_mapped_buffer_descriptor, validate_sampler_descriptor, validate_texture_descriptor,
    validate_texture_view,
};

fn descriptor(usage: BufferUsages, memory: MemoryIntent) -> BufferDescriptor {
    BufferDescriptor {
        label: None,
        size: 16,
        usage,
        memory,
    }
}

fn texture_descriptor(dimension: TextureDimension) -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: if dimension == TextureDimension::D3 {
                8
            } else {
                1
            },
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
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

fn texture_capabilities() -> GraphicsCapabilities {
    capabilities_with(&[TextureFormat::Rgba8Unorm], GraphicsFeatures::empty())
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

#[test]
fn mapped_read_buffer_regression_requires_copy_dst_and_cpu_readback() {
    // Old wgpu enforced the usage subset but ignored intent; old Metal rejected only
    // GpuOnly intent and allowed any mapped usage combination.
    assert!(validate_mapped_buffer_descriptor(&descriptor(
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        MemoryIntent::CpuReadback,
    ))
    .is_ok());
    assert!(validate_mapped_buffer_descriptor(&descriptor(
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        MemoryIntent::CpuWriteOften,
    ))
    .is_err());
    assert!(validate_mapped_buffer_descriptor(&descriptor(
        BufferUsages::MAP_READ | BufferUsages::VERTEX,
        MemoryIntent::CpuReadback,
    ))
    .is_err());
}

#[test]
fn texture_extent_limit_regression_uses_typed_errors() {
    // Old wgpu result: a generic InvalidDescriptor; old Metal result: a dimension-specific
    // InvalidDescriptor. The shared result is a LimitExceeded naming the declared limit.
    let mut capabilities = texture_capabilities();

    capabilities.limits.max_texture_dimension_1d = 4;
    let mut d1 = texture_descriptor(TextureDimension::D1);
    d1.size.height = 1;
    assert_limit(
        validate_texture_descriptor(&d1, &capabilities).unwrap_err(),
        "max_texture_dimension_1d",
        8,
        4,
    );

    capabilities.limits.max_texture_dimension_1d =
        GraphicsLimits::default().max_texture_dimension_1d;
    capabilities.limits.max_texture_dimension_2d = 4;
    let d2 = texture_descriptor(TextureDimension::D2);
    assert_limit(
        validate_texture_descriptor(&d2, &capabilities).unwrap_err(),
        "max_texture_dimension_2d",
        8,
        4,
    );

    capabilities.limits.max_texture_dimension_2d =
        GraphicsLimits::default().max_texture_dimension_2d;
    capabilities.limits.max_texture_array_layers = 1;
    let mut array = texture_descriptor(TextureDimension::D2);
    array.size.depth_or_array_layers = 2;
    assert_limit(
        validate_texture_descriptor(&array, &capabilities).unwrap_err(),
        "max_texture_array_layers",
        2,
        1,
    );

    capabilities.limits.max_texture_array_layers =
        GraphicsLimits::default().max_texture_array_layers;
    capabilities.limits.max_texture_dimension_3d = 4;
    let d3 = texture_descriptor(TextureDimension::D3);
    assert_limit(
        validate_texture_descriptor(&d3, &capabilities).unwrap_err(),
        "max_texture_dimension_3d",
        8,
        4,
    );
}

#[test]
fn multisampled_texture_regression_uses_strict_portable_usage() {
    // Old wgpu result: COPY_SRC and COPY_DST were accepted on otherwise-valid multisampled
    // textures; old Metal result: copy usages were rejected, but arrays and textures without
    // RENDER_ATTACHMENT were accepted.
    let capabilities = texture_capabilities();
    let mut descriptor = texture_descriptor(TextureDimension::D2);
    descriptor.sample_count = 4;
    descriptor.usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_ok());

    for forbidden_usage in [
        TextureUsages::COPY_SRC,
        TextureUsages::COPY_DST,
        TextureUsages::STORAGE_BINDING,
    ] {
        let mut rejected = descriptor.clone();
        rejected.usage |= forbidden_usage;
        assert!(
            validate_texture_descriptor(&rejected, &capabilities).is_err(),
            "multisampled texture accepted forbidden usage {forbidden_usage:?}"
        );
    }

    let mut missing_render_attachment = descriptor.clone();
    missing_render_attachment.usage = TextureUsages::TEXTURE_BINDING;
    assert!(validate_texture_descriptor(&missing_render_attachment, &capabilities).is_err());

    let mut array = descriptor.clone();
    array.size.depth_or_array_layers = 2;
    assert!(validate_texture_descriptor(&array, &capabilities).is_err());

    let mut three_dimensional = descriptor.clone();
    three_dimensional.dimension = TextureDimension::D3;
    assert!(validate_texture_descriptor(&three_dimensional, &capabilities).is_err());

    let mut mipmapped = descriptor;
    mipmapped.mip_level_count = 2;
    assert!(validate_texture_descriptor(&mipmapped, &capabilities).is_err());
}

#[test]
fn texture_view_formats_regression_require_unique_supported_opposites() {
    // Old wgpu result: base, duplicate, and unreported same-family formats were accepted; old
    // Metal result: those were rejected, and compressed linear/sRGB counterparts were rejected.
    let capabilities = capabilities_with(
        &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb],
        GraphicsFeatures::empty(),
    );
    let mut descriptor = texture_descriptor(TextureDimension::D2);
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
    let mut compressed = descriptor;
    compressed.format = TextureFormat::Bc1RgbaUnorm;
    compressed.view_formats = vec![TextureFormat::Bc1RgbaUnormSrgb];
    assert!(validate_texture_descriptor(&compressed, &compressed_capabilities).is_ok());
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
    let mut missing_color = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        ..SamplerDescriptor::default()
    };
    assert!(validate_sampler_descriptor(&missing_color, &capabilities).is_err());

    missing_color.address_mode_u = AddressMode::ClampToEdge;
    missing_color.border_color = Some(SamplerBorderColor::OpaqueBlack);
    assert!(validate_sampler_descriptor(&missing_color, &capabilities).is_err());
}

#[test]
fn sampler_clamp_to_border_feature_regression_is_shared() {
    // Old wgpu result: RequiredFeatureMissing; old Metal result: Ok.
    let capabilities = capabilities_with(&[], GraphicsFeatures::empty());
    let descriptor = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        border_color: Some(SamplerBorderColor::OpaqueBlack),
        ..SamplerDescriptor::default()
    };
    assert!(matches!(
        validate_sampler_descriptor(&descriptor, &capabilities),
        Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_BORDER"
        })
    ));
}

#[test]
fn sampler_zero_border_feature_regression_is_shared() {
    // Old wgpu result: RequiredFeatureMissing; old Metal result: Ok.
    let capabilities = capabilities_with(&[], GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER);
    let descriptor = SamplerDescriptor {
        address_mode_u: AddressMode::ClampToBorder,
        border_color: Some(SamplerBorderColor::Zero),
        ..SamplerDescriptor::default()
    };
    assert!(matches!(
        validate_sampler_descriptor(&descriptor, &capabilities),
        Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_ZERO"
        })
    ));
}

#[test]
fn d3_texture_view_regression_has_no_array_layers() {
    // Old wgpu result: None was required but normalized to the texture depth; old Metal
    // result: None and Some(1) were both accepted as D3 views.
    let texture = texture_descriptor(TextureDimension::D3);
    let view = TextureViewDescriptor::default();
    let validated = validate_texture_view(&view, &texture).unwrap();
    assert_eq!(validated.array_layer_count, 1);

    let explicit_layer_count = TextureViewDescriptor {
        array_layer_count: Some(1),
        ..view.clone()
    };
    assert!(validate_texture_view(&explicit_layer_count, &texture).is_err());

    let nonzero_base_layer = TextureViewDescriptor {
        base_array_layer: 1,
        ..view
    };
    assert!(validate_texture_view(&nonzero_base_layer, &texture).is_err());
}

#[test]
fn implicit_view_dimension_regression_follows_the_texture() {
    // Old wgpu result: D2, taken from the view's own layer count, which disagreed with the
    // native view wgpu creates when the descriptor omits a dimension. Old Metal result:
    // D2Array. A bind-group layout declaring D2 was accepted by wgpu and rejected by Metal.
    let mut texture = texture_descriptor(TextureDimension::D2);
    texture.size.depth_or_array_layers = 4;

    let single_layer = TextureViewDescriptor {
        base_array_layer: 2,
        array_layer_count: Some(1),
        ..TextureViewDescriptor::default()
    };
    let validated = validate_texture_view(&single_layer, &texture).unwrap();
    assert_eq!(validated.dimension, TextureViewDimension::D2Array);
    assert_eq!(validated.array_layer_count, 1);

    let mut single_layer_texture = texture_descriptor(TextureDimension::D2);
    single_layer_texture.size.depth_or_array_layers = 1;
    let validated =
        validate_texture_view(&TextureViewDescriptor::default(), &single_layer_texture).unwrap();
    assert_eq!(validated.dimension, TextureViewDimension::D2);
}

#[test]
fn multisampled_cube_view_regression_is_rejected() {
    // Old wgpu result: Ok; old Metal result: InvalidDescriptor.
    let mut texture = texture_descriptor(TextureDimension::D2);
    texture.size.depth_or_array_layers = 6;
    texture.sample_count = 4;
    let view = TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..TextureViewDescriptor::default()
    };
    assert!(validate_texture_view(&view, &texture).is_err());
}

use acacia_core::FilterMode;

use super::{
    validate_buffer_descriptor, validate_query_set_descriptor, validate_sampler_descriptor,
    validate_texture_descriptor, validate_texture_view,
};
use crate::{
    AddressMode, BufferDescriptor, BufferUsages, DescriptorValidationError, Extent3d, Fact, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, MemoryIntent, QuerySetDescriptor, QueryType, RhiError, SamplerBorderColor,
    SamplerDescriptor, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureFormatCapabilities,
    TextureFormatFeatures, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};

fn capabilities_with(formats: &[TextureFormat], features: GraphicsFeatures) -> GraphicsCapabilities {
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

fn buffer_descriptor(usage: BufferUsages, memory: MemoryIntent) -> BufferDescriptor {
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
            depth_or_array_layers: if dimension == TextureDimension::D3 { 8 } else { 1 },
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
fn timestamp_query_sets_require_timestamp_query_feature() {
    let descriptor = QuerySetDescriptor {
        label: None,
        ty: QueryType::Timestamp,
        count: 1,
    };
    let without_feature = texture_capabilities();
    assert!(matches!(
        validate_query_set_descriptor(&descriptor, &without_feature),
        Err(RhiError::RequiredFeatureMissing {
            feature: "TIMESTAMP_QUERY"
        })
    ));

    let with_feature = capabilities_with(&[], GraphicsFeatures::TIMESTAMP_QUERY);
    assert!(validate_query_set_descriptor(&descriptor, &with_feature).is_ok());
}

#[test]
fn oversized_buffer_regression_uses_limit_exceeded() {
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
fn mapped_read_buffer_regression_requires_copy_dst_and_cpu_readback() {
    let capabilities = texture_capabilities();
    assert!(
        validate_buffer_descriptor(
            &buffer_descriptor(
                BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                MemoryIntent::CpuReadback,
            ),
            &capabilities,
        )
        .is_ok()
    );
    assert!(
        validate_buffer_descriptor(
            &buffer_descriptor(
                BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                MemoryIntent::CpuWriteOften,
            ),
            &capabilities,
        )
        .is_err()
    );
    assert!(
        validate_buffer_descriptor(
            &buffer_descriptor(BufferUsages::MAP_READ | BufferUsages::VERTEX, MemoryIntent::CpuReadback,),
            &capabilities,
        )
        .is_err()
    );
}

#[test]
fn transient_attachment_buffer_regression_is_rejected() {
    let descriptor = buffer_descriptor(BufferUsages::COPY_DST, MemoryIntent::TransientAttachment);
    assert!(validate_buffer_descriptor(&descriptor, &texture_capabilities()).is_err());
}

#[test]
fn transient_attachment_texture_requires_attachment_only_usage() {
    let mut descriptor = texture_descriptor(TextureDimension::D2);
    descriptor.memory = MemoryIntent::TransientAttachment;
    descriptor.usage = TextureUsages::RENDER_ATTACHMENT;
    assert!(validate_texture_descriptor(&descriptor, &texture_capabilities()).is_ok());

    descriptor.usage |= TextureUsages::TEXTURE_BINDING;
    assert!(validate_texture_descriptor(&descriptor, &texture_capabilities()).is_err());
}

#[test]
fn transient_attachment_usage_keeps_existing_error_precedence() {
    let mut capabilities = texture_capabilities();
    capabilities.limits.max_texture_dimension_2d = 4;
    let mut descriptor = texture_descriptor(TextureDimension::D2);
    descriptor.memory = MemoryIntent::TransientAttachment;
    assert_limit(
        validate_texture_descriptor(&descriptor, &capabilities).unwrap_err(),
        "max_texture_dimension_2d",
        8,
        4,
    );
}

#[test]
fn texture_extent_limit_regression_uses_typed_errors() {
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

    capabilities.limits.max_texture_dimension_1d = GraphicsLimits::default().max_texture_dimension_1d;
    capabilities.limits.max_texture_dimension_2d = 4;
    let d2 = texture_descriptor(TextureDimension::D2);
    assert_limit(
        validate_texture_descriptor(&d2, &capabilities).unwrap_err(),
        "max_texture_dimension_2d",
        8,
        4,
    );

    capabilities.limits.max_texture_dimension_2d = GraphicsLimits::default().max_texture_dimension_2d;
    capabilities.limits.max_texture_array_layers = 1;
    let mut array = texture_descriptor(TextureDimension::D2);
    array.size.depth_or_array_layers = 2;
    assert_limit(
        validate_texture_descriptor(&array, &capabilities).unwrap_err(),
        "max_texture_array_layers",
        2,
        1,
    );

    capabilities.limits.max_texture_array_layers = GraphicsLimits::default().max_texture_array_layers;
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
fn d1_texture_regression_rejects_array_layers() {
    let capabilities = texture_capabilities();
    let mut descriptor = texture_descriptor(TextureDimension::D1);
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
fn texture_block_extent_regression_uses_portable_format_facts() {
    let capabilities = capabilities_with(&[TextureFormat::Bc1RgbaUnorm], GraphicsFeatures::empty());
    let mut descriptor = texture_descriptor(TextureDimension::D2);
    descriptor.size.width = 6;
    descriptor.format = TextureFormat::Bc1RgbaUnorm;
    assert!(validate_texture_descriptor(&descriptor, &capabilities).is_err());
}

#[test]
fn compressed_texture_regression_uses_portable_dimension_rules() {
    let capabilities = capabilities_with(&[TextureFormat::Bc1RgbaUnorm], GraphicsFeatures::empty());
    let mut d1 = texture_descriptor(TextureDimension::D1);
    d1.size.height = 1;
    d1.format = TextureFormat::Bc1RgbaUnorm;
    assert!(matches!(
        validate_texture_descriptor(&d1, &capabilities),
        Err(RhiError::InvalidDescriptor {
            reason: DescriptorValidationError::TextureExtentNotBlockAligned {
                format: TextureFormat::Bc1RgbaUnorm,
                ..
            },
            ..
        })
    ));

    let mut d3 = texture_descriptor(TextureDimension::D3);
    d3.format = TextureFormat::Bc1RgbaUnorm;
    assert!(matches!(
        validate_texture_descriptor(&d3, &capabilities),
        Err(RhiError::InvalidDescriptor {
            reason: DescriptorValidationError::Compressed3dTextureUnsupported {
                format: TextureFormat::Bc1RgbaUnorm,
            },
            ..
        })
    ));
}

#[test]
fn texture_view_formats_regression_require_unique_supported_opposites() {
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
    descriptor.format = TextureFormat::Bc1RgbaUnorm;
    descriptor.view_formats = vec![TextureFormat::Bc1RgbaUnormSrgb];
    assert!(validate_texture_descriptor(&descriptor, &compressed_capabilities).is_ok());
}

fn two_plane_texture() -> TextureDescriptor {
    TextureDescriptor {
        format: TextureFormat::Nv12,
        ..texture_descriptor(TextureDimension::D2)
    }
}

#[test]
fn a_two_plane_texture_is_one_even_single_sample_2d_picture() {
    let capabilities = capabilities_with(&[TextureFormat::Nv12], GraphicsFeatures::empty());
    let refused = |descriptor: &TextureDescriptor| {
        matches!(
            validate_texture_descriptor(descriptor, &capabilities),
            Err(RhiError::InvalidDescriptor {
                reason: DescriptorValidationError::InvalidMultiPlanarTexture {
                    format: TextureFormat::Nv12,
                    ..
                },
                ..
            })
        )
    };
    assert!(validate_texture_descriptor(&two_plane_texture(), &capabilities).is_ok());

    let mut odd = two_plane_texture();
    odd.size.width = 7;
    assert!(refused(&odd));
    let mut layered = two_plane_texture();
    layered.size.depth_or_array_layers = 2;
    assert!(refused(&layered));
    let mut mipped = two_plane_texture();
    mipped.mip_level_count = 2;
    assert!(refused(&mipped));
    let mut multisampled = two_plane_texture();
    multisampled.sample_count = 4;
    multisampled.usage = TextureUsages::RENDER_ATTACHMENT;
    assert!(refused(&multisampled));
    let mut reinterpreted = two_plane_texture();
    reinterpreted.view_formats = vec![TextureFormat::R8Unorm];
    assert!(refused(&reinterpreted));
    let mut volume = two_plane_texture();
    volume.dimension = TextureDimension::D3;
    assert!(refused(&volume));
}

#[test]
fn a_two_plane_texture_is_viewed_one_plane_at_a_time_as_that_plane_format() {
    let texture = two_plane_texture();
    let plane = |aspect, format| TextureViewDescriptor {
        aspect,
        format,
        ..TextureViewDescriptor::default()
    };

    let luma = validate_texture_view(&plane(TextureAspect::Plane0, None), &texture).unwrap();
    let chroma = validate_texture_view(&plane(TextureAspect::Plane1, Some(TextureFormat::Rg8Unorm)), &texture).unwrap();
    assert_eq!(luma.format, TextureFormat::R8Unorm);
    assert_eq!(chroma.format, TextureFormat::Rg8Unorm);

    assert!(matches!(
        validate_texture_view(&plane(TextureAspect::All, None), &texture),
        Err(RhiError::InvalidDescriptor {
            reason: DescriptorValidationError::MultiPlanarViewRequiresPlaneAspect {
                format: TextureFormat::Nv12,
                aspect: TextureAspect::All,
            },
            ..
        })
    ));
    assert!(matches!(
        validate_texture_view(&plane(TextureAspect::Plane1, Some(TextureFormat::R8Unorm)), &texture),
        Err(RhiError::InvalidDescriptor {
            reason: DescriptorValidationError::MultiPlanarViewFormatMismatch {
                aspect: TextureAspect::Plane1,
                expected: TextureFormat::Rg8Unorm,
                actual: TextureFormat::R8Unorm,
            },
            ..
        })
    ));
    assert!(
        validate_texture_view(
            &plane(TextureAspect::Plane0, None),
            &texture_descriptor(TextureDimension::D2)
        )
        .is_err()
    );
}

#[test]
fn a_single_plane_texture_view_reinterprets_only_a_declared_view_format() {
    let mut texture = texture_descriptor(TextureDimension::D2);
    texture.view_formats = vec![TextureFormat::Rgba8UnormSrgb];
    let view = |format| TextureViewDescriptor {
        format: Some(format),
        ..TextureViewDescriptor::default()
    };

    let declared = validate_texture_view(&view(TextureFormat::Rgba8UnormSrgb), &texture).unwrap();
    assert_eq!(declared.format, TextureFormat::Rgba8UnormSrgb);
    assert!(matches!(
        validate_texture_view(&view(TextureFormat::Bgra8Unorm), &texture),
        Err(RhiError::InvalidDescriptor {
            reason: DescriptorValidationError::TextureViewFormatNotDeclared {
                texture_format: TextureFormat::Rgba8Unorm,
                view_format: TextureFormat::Bgra8Unorm,
            },
            ..
        })
    ));
}

#[test]
fn d3_texture_view_regression_has_no_array_layers() {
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
fn d1_texture_view_regression_requires_zero_base_layer_explicitly() {
    let mut texture = texture_descriptor(TextureDimension::D1);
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
    let mut texture = texture_descriptor(TextureDimension::D3);
    texture.size.depth_or_array_layers = 0;
    assert!(validate_texture_view(&TextureViewDescriptor::default(), &texture).is_err());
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
    let validated = validate_texture_view(&TextureViewDescriptor::default(), &single_layer_texture).unwrap();
    assert_eq!(validated.dimension, TextureViewDimension::D2);
}

#[test]
fn multisampled_cube_view_regression_is_rejected() {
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

#[test]
fn a_cube_array_view_needs_square_single_sampled_whole_cubes() {
    let cube_array = TextureViewDescriptor {
        dimension: Some(TextureViewDimension::CubeArray),
        ..TextureViewDescriptor::default()
    };
    let view_of = |width, layers, sample_count| {
        let mut texture = texture_descriptor(TextureDimension::D2);
        texture.size.width = width;
        texture.size.depth_or_array_layers = layers;
        texture.sample_count = sample_count;
        validate_texture_view(&cube_array, &texture)
    };
    let validated = view_of(8, 12, 1).expect("two square cubes");
    assert_eq!(validated.dimension, TextureViewDimension::CubeArray);
    assert_eq!(validated.array_layer_count, 12);
    assert!(view_of(4, 12, 1).is_err(), "faces that are not square");
    assert!(view_of(8, 7, 1).is_err(), "a partial cube");
    assert!(view_of(8, 12, 4).is_err(), "a multisampled texture");
}

#[test]
fn anisotropic_sampler_regression_requires_linear_filters() {
    let capabilities = capabilities_with(&[], GraphicsFeatures::empty());
    let mut descriptor = SamplerDescriptor {
        max_anisotropy: 2,
        ..SamplerDescriptor::default()
    };
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_err());

    descriptor.mag_filter = FilterMode::Linear;
    descriptor.min_filter = FilterMode::Linear;
    descriptor.mipmap_filter = FilterMode::Linear;
    assert!(validate_sampler_descriptor(&descriptor, &capabilities).is_ok());
}

#[test]
fn sampler_border_coherence_regression_is_shared() {
    let capabilities = capabilities_with(
        &[],
        GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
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

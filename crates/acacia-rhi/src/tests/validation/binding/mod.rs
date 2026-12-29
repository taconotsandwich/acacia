use acacia_core::{CompareFunction, FilterMode};

use super::{
    validate_bind_group_layout, validate_bind_group_shape, validate_buffer_binding, validate_buffer_descriptor,
    validate_sampler_binding, validate_texture_binding,
};
use crate::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLayoutHandle,
    BindGroupLifetime, BindingResource, BindingType, BufferBindingType, BufferDescriptor, BufferUsages, Extent3d, Fact,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, MemoryIntent, RhiError, SamplerBindingType,
    SamplerDescriptor, SamplerHandle, ShaderStages, StorageTextureAccess, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureFormatCapabilities, TextureFormatFeatures, TextureSampleType,
    TextureUsages, TextureViewDimension,
};

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits {
            max_bindings_per_bind_group: 8,
            max_binding_array_sampled_image_elements_per_shader_stage: 8,
            max_binding_array_storage_image_elements_per_shader_stage: 8,
            max_binding_array_uniform_buffer_elements_per_shader_stage: 8,
            max_binding_array_storage_buffer_elements_per_shader_stage: 8,
            max_binding_array_sampler_elements_per_shader_stage: 8,
            max_dynamic_uniform_buffers_per_pipeline_layout: 4,
            max_dynamic_storage_buffers_per_pipeline_layout: 4,
            max_uniform_buffer_binding_size: 64,
            max_storage_buffer_binding_size: 64,
            min_uniform_buffer_offset_alignment: 4,
            min_storage_buffer_offset_alignment: 4,
            ..GraphicsLimits::default()
        },
        formats: vec![
            TextureFormatCapabilities {
                format: TextureFormat::Rgba8Unorm,
                allowed_usages: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
                features: TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::STORAGE_WRITE_ONLY,
            },
            TextureFormatCapabilities {
                format: TextureFormat::Depth32Float,
                allowed_usages: TextureUsages::TEXTURE_BINDING,
                features: TextureFormatFeatures::empty(),
            },
        ],
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn entry(binding: u32, ty: BindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::VERTEX,
        ty,
        count: None,
    }
}

fn layout(entries: Vec<BindGroupLayoutEntry>) -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor { label: None, entries }
}

fn uniform(dynamic: bool, minimum: Option<u64>) -> BindingType {
    BindingType::Buffer {
        ty: BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: minimum,
    }
}

fn storage(dynamic: bool, minimum: Option<u64>) -> BindingType {
    BindingType::Buffer {
        ty: BufferBindingType::Storage { read_only: false },
        has_dynamic_offset: dynamic,
        min_binding_size: minimum,
    }
}

fn buffer(usage: BufferUsages) -> BufferDescriptor {
    BufferDescriptor {
        label: None,
        size: 128,
        usage,
        memory: MemoryIntent::GpuOnly,
    }
}

fn texture(format: TextureFormat, usage: TextureUsages) -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 2,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

fn sampled(sample_type: TextureSampleType) -> BindGroupLayoutEntry {
    entry(
        0,
        BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

fn storage_texture(access: StorageTextureAccess) -> BindGroupLayoutEntry {
    entry(
        0,
        BindingType::StorageTexture {
            access,
            format: TextureFormat::Rgba8Unorm,
            view_dimension: TextureViewDimension::D2,
        },
    )
}

fn assert_invalid_descriptor(result: crate::RhiResult<()>) {
    assert!(matches!(result, Err(RhiError::InvalidDescriptor { .. })));
}

#[test]
fn layout_descriptor_count_limit_is_typed() {
    let mut caps = capabilities();
    caps.limits.max_bindings_per_bind_group = 1;
    let descriptor = layout(vec![
        entry(0, BindingType::Sampler(SamplerBindingType::Filtering)),
        entry(1, BindingType::Sampler(SamplerBindingType::Filtering)),
    ]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_bindings_per_bind_group",
            required: 2,
            supported: 1,
        })
    ));
}

#[test]
fn layout_binding_index_limit_is_typed() {
    let mut caps = capabilities();
    caps.limits.max_bindings_per_bind_group = 4;
    let descriptor = layout(vec![entry(4, BindingType::Sampler(SamplerBindingType::Filtering))]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_bindings_per_bind_group",
            required: 5,
            supported: 4,
        })
    ));
}

#[test]
fn layout_unknown_shader_stages_are_rejected() {
    let mut value = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    value.visibility = ShaderStages::from_bits_retain(0x80);
    assert_invalid_descriptor(validate_bind_group_layout(&layout(vec![value]), &capabilities()));
}

#[test]
fn binding_array_capabilities_replace_backend_blanket() {
    let mut value = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    value.count = Some(4);
    let descriptor = layout(vec![value]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &capabilities()),
        Err(RhiError::RequiredFeatureMissing {
            feature: "TEXTURE_BINDING_ARRAY"
        })
    ));
    let mut caps = capabilities();
    caps.features = GraphicsFeatures::TEXTURE_BINDING_ARRAY;
    assert!(validate_bind_group_layout(&descriptor, &caps).is_ok());

    let mut storage_array = entry(0, storage(false, None));
    storage_array.count = Some(2);
    assert!(matches!(
        validate_bind_group_layout(&layout(vec![storage_array]), &caps),
        Err(RhiError::RequiredFeatureMissing {
            feature: "BUFFER_BINDING_ARRAY and STORAGE_RESOURCE_BINDING_ARRAY"
        })
    ));
}

#[test]
fn binding_array_limit_is_typed() {
    let mut value = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    value.count = Some(9);
    let descriptor = layout(vec![value]);
    let mut caps = capabilities();
    caps.features = GraphicsFeatures::TEXTURE_BINDING_ARRAY;
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_binding_array_sampler_elements_per_shader_stage",
            required: 9,
            supported: 8,
        })
    ));

    let mut buffer_array = entry(0, uniform(false, None));
    buffer_array.count = Some(9);
    caps.features = GraphicsFeatures::BUFFER_BINDING_ARRAY;
    assert!(matches!(
        validate_bind_group_layout(&layout(vec![buffer_array]), &caps),
        Err(RhiError::LimitExceeded {
            name: "max_binding_array_uniform_buffer_elements_per_shader_stage",
            required: 9,
            supported: 8,
        })
    ));
}

#[test]
fn binding_arrays_and_dynamic_offsets_cannot_mix() {
    let mut array = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    array.count = Some(1);
    let descriptor = layout(vec![array, entry(1, uniform(true, None))]);
    let mut caps = capabilities();
    caps.features = GraphicsFeatures::TEXTURE_BINDING_ARRAY;
    assert_invalid_descriptor(validate_bind_group_layout(&descriptor, &caps));

    let mut dynamic_array = entry(0, uniform(true, None));
    dynamic_array.count = Some(1);
    caps.features = GraphicsFeatures::BUFFER_BINDING_ARRAY;
    assert_invalid_descriptor(validate_bind_group_layout(&layout(vec![dynamic_array]), &caps));
}

#[test]
fn minimum_binding_size_limit_is_typed() {
    let descriptor = layout(vec![entry(0, uniform(false, Some(65)))]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &capabilities()),
        Err(RhiError::LimitExceeded {
            name: "max_uniform_buffer_binding_size",
            required: 65,
            supported: 64,
        })
    ));
}

#[test]
fn comparison_sampler_uses_feature_error() {
    let descriptor = layout(vec![entry(0, BindingType::Sampler(SamplerBindingType::Comparison))]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &capabilities()),
        Err(RhiError::RequiredFeatureMissing {
            feature: "COMPARISON_SAMPLERS"
        })
    ));
}

#[test]
fn storage_texture_layout_uses_descriptor_error() {
    let caps = GraphicsCapabilities {
        formats: Vec::new(),
        ..capabilities()
    };
    let descriptor = layout(vec![storage_texture(StorageTextureAccess::WriteOnly)]);
    assert_invalid_descriptor(validate_bind_group_layout(&descriptor, &caps));
}

#[test]
fn layout_dynamic_buffer_limits_are_typed() {
    let mut caps = capabilities();
    caps.limits.max_dynamic_uniform_buffers_per_pipeline_layout = 1;
    let uniforms = layout(vec![entry(0, uniform(true, None)), entry(1, uniform(true, None))]);
    assert!(matches!(
        validate_bind_group_layout(&uniforms, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_dynamic_uniform_buffers_per_pipeline_layout",
            ..
        })
    ));
    caps.limits.max_dynamic_storage_buffers_per_pipeline_layout = 1;
    let storage_buffers = layout(vec![entry(0, storage(true, None)), entry(1, storage(true, None))]);
    assert!(matches!(
        validate_bind_group_layout(&storage_buffers, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_dynamic_storage_buffers_per_pipeline_layout",
            ..
        })
    ));
}

#[test]
fn binding_array_shape_is_validated() {
    let layout_handle = BindGroupLayoutHandle::from_parts(1, 1).unwrap();
    let mut array_entry = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    array_entry.count = Some(2);
    let wrong_count = BindGroupDescriptor {
        label: None,
        layout: layout_handle,
        entries: vec![BindGroupEntry {
            binding: 0,
            resource: BindingResource::SamplerArray(vec![SamplerHandle::from_parts(1, 1).unwrap()]),
        }],
        lifetime: BindGroupLifetime::Transient,
    };
    assert_invalid_descriptor(validate_bind_group_shape(
        &wrong_count,
        &layout(vec![array_entry.clone()]),
    ));

    let empty = BindGroupDescriptor {
        entries: vec![BindGroupEntry {
            binding: 0,
            resource: BindingResource::SamplerArray(Vec::new()),
        }],
        ..wrong_count.clone()
    };
    assert_invalid_descriptor(validate_bind_group_shape(&empty, &layout(vec![array_entry.clone()])));

    let too_many = BindGroupDescriptor {
        entries: vec![BindGroupEntry {
            binding: 0,
            resource: BindingResource::SamplerArray(vec![SamplerHandle::from_parts(1, 1).unwrap(); 3]),
        }],
        ..wrong_count
    };
    assert_invalid_descriptor(validate_bind_group_shape(&too_many, &layout(vec![array_entry])));
}

#[test]
fn buffer_binding_size_limit_is_typed() {
    let layout_entry = entry(0, uniform(false, None));
    assert!(matches!(
        validate_buffer_binding(&layout_entry, &buffer(BufferUsages::UNIFORM), 0, 65, &capabilities(),),
        Err(RhiError::LimitExceeded {
            name: "max_uniform_buffer_binding_size",
            required: 65,
            supported: 64,
        })
    ));
}

#[test]
fn empty_buffer_binding_is_rejected() {
    assert_invalid_descriptor(validate_buffer_binding(
        &entry(0, uniform(false, None)),
        &buffer(BufferUsages::UNIFORM),
        0,
        0,
        &capabilities(),
    ));
}

#[test]
fn buffer_binding_alignment_is_descriptor_error() {
    let layout_entry = entry(0, uniform(false, None));
    assert_invalid_descriptor(validate_buffer_binding(
        &layout_entry,
        &buffer(BufferUsages::UNIFORM),
        2,
        16,
        &capabilities(),
    ));
}

#[test]
fn storage_buffer_binding_size_is_four_byte_aligned() {
    let layout_entry = entry(0, storage(false, None));
    assert_invalid_descriptor(validate_buffer_binding(
        &layout_entry,
        &buffer(BufferUsages::STORAGE),
        0,
        6,
        &capabilities(),
    ));
}

#[test]
fn sampler_binding_mismatch_is_descriptor_error() {
    let layout_entry = entry(0, BindingType::Sampler(SamplerBindingType::Comparison));
    assert_invalid_descriptor(validate_sampler_binding(&layout_entry, &SamplerDescriptor::default()));
}

#[test]
fn each_sampler_binding_takes_only_the_samplers_it_can_sample_with() {
    let binding = |ty| entry(0, BindingType::Sampler(ty));
    let plain = SamplerDescriptor::default();
    let comparing = SamplerDescriptor {
        compare: Some(CompareFunction::Never),
        ..SamplerDescriptor::default()
    };
    let linear = SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        ..SamplerDescriptor::default()
    };
    validate_sampler_binding(&binding(SamplerBindingType::Filtering), &plain).expect("filtering takes plain");
    validate_sampler_binding(&binding(SamplerBindingType::Filtering), &linear).expect("filtering takes linear");
    validate_sampler_binding(&binding(SamplerBindingType::NonFiltering), &plain).expect("nearest is unfiltered");
    validate_sampler_binding(&binding(SamplerBindingType::Comparison), &comparing).expect("comparison compares");
    assert_invalid_descriptor(validate_sampler_binding(
        &binding(SamplerBindingType::Filtering),
        &comparing,
    ));
    assert_invalid_descriptor(validate_sampler_binding(
        &binding(SamplerBindingType::NonFiltering),
        &comparing,
    ));
    assert_invalid_descriptor(validate_sampler_binding(
        &binding(SamplerBindingType::NonFiltering),
        &linear,
    ));
}

#[test]
fn sampled_texture_requires_exact_sample_class() {
    let layout_entry = sampled(TextureSampleType::Float { filterable: false });
    assert_invalid_descriptor(validate_texture_binding(
        &layout_entry,
        &texture(TextureFormat::Depth32Float, TextureUsages::TEXTURE_BINDING),
        TextureFormat::Depth32Float,
        TextureViewDimension::D2,
        TextureAspect::All,
        1,
        &capabilities(),
    ));
}

#[test]
fn a_plane_view_of_a_two_plane_texture_binds_as_a_filtered_float_texture() {
    let plane = |format| TextureFormatCapabilities {
        format,
        allowed_usages: TextureUsages::TEXTURE_BINDING,
        features: TextureFormatFeatures::FILTERABLE,
    };
    let caps = GraphicsCapabilities {
        formats: vec![plane(TextureFormat::R8Unorm), plane(TextureFormat::Rg8Unorm)],
        ..capabilities()
    };
    let video = texture(TextureFormat::Nv12, TextureUsages::TEXTURE_BINDING);
    let filtered = sampled(TextureSampleType::Float { filterable: true });
    for (aspect, format) in [
        (TextureAspect::Plane0, TextureFormat::R8Unorm),
        (TextureAspect::Plane1, TextureFormat::Rg8Unorm),
    ] {
        validate_texture_binding(&filtered, &video, format, TextureViewDimension::D2, aspect, 1, &caps)
            .expect("a plane view samples as a whole texel of its plane's format");
    }

    // A single-plane texture has no plane to view, so the same aspect names
    // no texel there.
    assert_invalid_descriptor(validate_texture_binding(
        &filtered,
        &texture(TextureFormat::R8Unorm, TextureUsages::TEXTURE_BINDING),
        TextureFormat::R8Unorm,
        TextureViewDimension::D2,
        TextureAspect::Plane0,
        1,
        &caps,
    ));
}

#[test]
fn sampled_texture_format_is_rechecked_at_bind_time() {
    let sampled_entry = sampled(TextureSampleType::Float { filterable: false });
    let caps = GraphicsCapabilities {
        formats: Vec::new(),
        ..capabilities()
    };
    assert_invalid_descriptor(validate_texture_binding(
        &sampled_entry,
        &texture(TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2,
        TextureAspect::All,
        1,
        &caps,
    ));
}

#[test]
fn storage_texture_access_is_rechecked_at_bind_time() {
    let storage_entry = storage_texture(StorageTextureAccess::ReadOnly);
    assert_invalid_descriptor(validate_texture_binding(
        &storage_entry,
        &texture(TextureFormat::Rgba8Unorm, TextureUsages::STORAGE_BINDING),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2,
        TextureAspect::All,
        1,
        &capabilities(),
    ));
}

#[test]
fn sampled_texture_binding_shape_is_descriptor_error() {
    let layout_entry = sampled(TextureSampleType::Float { filterable: false });
    assert_invalid_descriptor(validate_texture_binding(
        &layout_entry,
        &texture(TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2Array,
        TextureAspect::All,
        1,
        &capabilities(),
    ));
}

#[test]
fn storage_texture_missing_usage_is_descriptor_error() {
    let storage_entry = storage_texture(StorageTextureAccess::WriteOnly);
    assert_invalid_descriptor(validate_texture_binding(
        &storage_entry,
        &texture(TextureFormat::Rgba8Unorm, TextureUsages::COPY_SRC),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2,
        TextureAspect::All,
        1,
        &capabilities(),
    ));
}

#[test]
fn storage_texture_binding_requires_one_mip() {
    let layout_entry = storage_texture(StorageTextureAccess::WriteOnly);
    assert_invalid_descriptor(validate_texture_binding(
        &layout_entry,
        &texture(TextureFormat::Rgba8Unorm, TextureUsages::STORAGE_BINDING),
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2,
        TextureAspect::All,
        2,
        &capabilities(),
    ));
}

#[test]
fn private_mapped_buffer_is_rejected() {
    let descriptor = BufferDescriptor {
        label: None,
        size: 16,
        usage: BufferUsages::MAP_READ,
        memory: MemoryIntent::GpuOnly,
    };
    assert!(validate_buffer_descriptor(&descriptor, &capabilities()).is_err());
}

#[test]
fn binding_arrays_preserve_descriptor_class_capacity_and_stage_totals() {
    let mut caps = capabilities();
    caps.features = GraphicsFeatures::all();
    caps.limits.max_binding_array_sampled_image_elements_per_shader_stage = 200;
    caps.limits.max_binding_array_storage_image_elements_per_shader_stage = 16;
    let mut image = sampled(TextureSampleType::Float { filterable: true });
    image.count = Some(64);
    let large_sampled = layout(vec![image.clone()]);
    assert!(validate_bind_group_layout(&large_sampled, &caps).is_ok());
    assert!(crate::validation::validate_stage_binding_limits(&[&large_sampled], &caps).is_ok());

    let cases = [
        (
            BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba8Unorm,
                view_dimension: TextureViewDimension::D2,
            },
            "max_binding_array_storage_image_elements_per_shader_stage",
            16,
        ),
        (
            uniform(false, None),
            "max_binding_array_uniform_buffer_elements_per_shader_stage",
            8,
        ),
        (
            storage(false, None),
            "max_binding_array_storage_buffer_elements_per_shader_stage",
            8,
        ),
        (
            BindingType::Sampler(SamplerBindingType::Filtering),
            "max_binding_array_sampler_elements_per_shader_stage",
            8,
        ),
        (
            image.ty,
            "max_binding_array_sampled_image_elements_per_shader_stage",
            200,
        ),
    ];
    for (ty, name, capacity) in cases {
        let mut array = entry(0, ty);
        array.count = Some(capacity + 1);
        let oversized = layout(vec![array.clone()]);
        let assert_limit = |result: crate::RhiResult<()>| {
            let Err(RhiError::LimitExceeded {
                name: actual_name,
                required,
                supported,
            }) = result
            else {
                panic!("expected {name} limit error, got {result:?}");
            };
            assert_eq!(
                (actual_name, required, supported),
                (name, u64::from(capacity + 1), u64::from(capacity))
            );
        };
        assert_limit(validate_bind_group_layout(&oversized, &caps));
        array.count = Some(capacity);
        let full = layout(vec![array]);
        assert!(validate_bind_group_layout(&full, &caps).is_ok());
        assert!(crate::validation::validate_stage_binding_limits(&[&full], &caps).is_ok());
        let mut scalar = entry(0, ty);
        scalar.count = Some(1);
        let extra = layout(vec![scalar]);
        assert_limit(crate::validation::validate_stage_binding_limits(
            &[&full, &extra],
            &caps,
        ));
    }
}

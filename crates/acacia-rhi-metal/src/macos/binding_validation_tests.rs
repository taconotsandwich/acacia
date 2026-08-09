use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutHandle, BindingResource, BindingType, BufferBindingType, BufferDescriptor,
    BufferUsages, Extent3d, Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits,
    MemoryIntent, RhiError, SamplerBindingType, SamplerDescriptor, SamplerHandle, ShaderStages,
    StorageTextureAccess, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureFormatCapabilities, TextureFormatFeatures, TextureSampleType, TextureUsages,
    TextureViewDimension,
};

use super::super::resource_validation::validate_buffer_descriptor;
use super::*;

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits {
            max_bindings_per_bind_group: 8,
            max_binding_array_elements_per_shader_stage: 8,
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
                features: TextureFormatFeatures::FILTERABLE
                    | TextureFormatFeatures::STORAGE_WRITE_ONLY,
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
    BindGroupLayoutDescriptor {
        label: None,
        entries,
    }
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

#[test]
fn layout_descriptor_count_limit_is_typed() {
    // Old wgpu result: LimitExceeded; old Metal result: InvalidDescriptor.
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
    // Old wgpu result: InvalidDescriptor; old Metal result: accepted.
    let mut caps = capabilities();
    caps.limits.max_bindings_per_bind_group = 4;
    let descriptor = layout(vec![entry(
        4,
        BindingType::Sampler(SamplerBindingType::Filtering),
    )]);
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
    // Old wgpu result: accepted after dropping unknown bits; old Metal result: InvalidDescriptor.
    let mut value = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    value.visibility = ShaderStages::from_bits_retain(0x80);
    assert!(matches!(
        validate_bind_group_layout(&layout(vec![value]), &capabilities()),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn binding_array_capabilities_replace_backend_blanket() {
    // Old wgpu result: feature-gated acceptance; old Metal result: always Unsupported.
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
    // Old wgpu result: LimitExceeded; old Metal result: Unsupported before checking the limit.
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
            name: "max_binding_array_elements_per_shader_stage",
            required: 9,
            supported: 8,
        })
    ));
}

#[test]
fn binding_arrays_and_dynamic_offsets_cannot_mix() {
    // Old wgpu result: InvalidDescriptor; old Metal result: blanket array Unsupported.
    let mut array = entry(0, BindingType::Sampler(SamplerBindingType::Filtering));
    array.count = Some(1);
    let descriptor = layout(vec![array, entry(1, uniform(true, None))]);
    let mut caps = capabilities();
    caps.features = GraphicsFeatures::TEXTURE_BINDING_ARRAY;
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &caps),
        Err(RhiError::InvalidDescriptor { .. })
    ));

    let mut dynamic_array = entry(0, uniform(true, None));
    dynamic_array.count = Some(1);
    caps.features = GraphicsFeatures::BUFFER_BINDING_ARRAY;
    assert!(matches!(
        validate_bind_group_layout(&layout(vec![dynamic_array]), &caps),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn minimum_binding_size_limit_is_typed() {
    // Old wgpu result: InvalidDescriptor; old Metal result: InvalidDescriptor.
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
    // Old wgpu result: RequiredFeatureMissing; old Metal result: Unsupported.
    let descriptor = layout(vec![entry(
        0,
        BindingType::Sampler(SamplerBindingType::Comparison),
    )]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &capabilities()),
        Err(RhiError::RequiredFeatureMissing {
            feature: "COMPARISON_SAMPLERS"
        })
    ));
}

#[test]
fn storage_texture_layout_uses_descriptor_error() {
    // Old wgpu result: InvalidDescriptor; old Metal result: Unsupported.
    let caps = GraphicsCapabilities {
        formats: Vec::new(),
        ..capabilities()
    };
    let descriptor = layout(vec![storage_texture(StorageTextureAccess::WriteOnly)]);
    assert!(matches!(
        validate_bind_group_layout(&descriptor, &caps),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn layout_dynamic_buffer_limits_are_typed() {
    // Old wgpu result: layout accepted; old Metal result: one generic InvalidDescriptor.
    let mut caps = capabilities();
    caps.limits.max_dynamic_uniform_buffers_per_pipeline_layout = 1;
    let uniforms = layout(vec![
        entry(0, uniform(true, None)),
        entry(1, uniform(true, None)),
    ]);
    assert!(matches!(
        validate_bind_group_layout(&uniforms, &caps),
        Err(RhiError::LimitExceeded {
            name: "max_dynamic_uniform_buffers_per_pipeline_layout",
            ..
        })
    ));
    caps.limits.max_dynamic_storage_buffers_per_pipeline_layout = 1;
    let storage_buffers = layout(vec![
        entry(0, storage(true, None)),
        entry(1, storage(true, None)),
    ]);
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
    // Old wgpu result: InvalidDescriptor for the wrong array length; old Metal result: the
    // blanket layout Unsupported made every binding-array shape unreachable.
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
    };
    assert!(matches!(
        validate_bind_group_shape(&wrong_count, &layout(vec![array_entry])),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn buffer_binding_size_limit_is_typed() {
    // Old wgpu result: InvalidDescriptor; old Metal result: UsageMismatch.
    let layout_entry = entry(0, uniform(false, None));
    assert!(matches!(
        validate_buffer_binding(
            &layout_entry,
            &buffer(BufferUsages::UNIFORM),
            0,
            65,
            &capabilities(),
        ),
        Err(RhiError::LimitExceeded {
            name: "max_uniform_buffer_binding_size",
            required: 65,
            supported: 64,
        })
    ));
}

#[test]
fn buffer_binding_alignment_is_descriptor_error() {
    // Old wgpu result: InvalidDescriptor; old Metal result: UsageMismatch.
    let layout_entry = entry(0, uniform(false, None));
    assert!(matches!(
        validate_buffer_binding(
            &layout_entry,
            &buffer(BufferUsages::UNIFORM),
            2,
            16,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn storage_buffer_binding_size_is_four_byte_aligned() {
    // Old wgpu result: InvalidDescriptor; old Metal result: accepted.
    let layout_entry = entry(0, storage(false, None));
    assert!(matches!(
        validate_buffer_binding(
            &layout_entry,
            &buffer(BufferUsages::STORAGE),
            0,
            6,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn sampler_binding_mismatch_is_descriptor_error() {
    // Old wgpu result: InvalidDescriptor; old Metal result: UsageMismatch.
    let layout_entry = entry(0, BindingType::Sampler(SamplerBindingType::Comparison));
    assert!(matches!(
        validate_sampler_binding(&layout_entry, &SamplerDescriptor::default()),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn sampled_texture_requires_exact_sample_class() {
    // Old wgpu result: accepted Depth as unfilterable Float; old Metal result: UsageMismatch.
    let layout_entry = sampled(TextureSampleType::Float { filterable: false });
    assert!(matches!(
        validate_texture_binding(
            &layout_entry,
            &texture(TextureFormat::Depth32Float, TextureUsages::TEXTURE_BINDING),
            TextureFormat::Depth32Float,
            TextureViewDimension::D2,
            TextureAspect::All,
            1,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn sampled_texture_format_is_rechecked_at_bind_time() {
    // Old wgpu result: accepted without rechecking format advertisement; old Metal result:
    // UsageMismatch for an unadvertised view format.
    let sampled_entry = sampled(TextureSampleType::Float { filterable: false });
    let caps = GraphicsCapabilities {
        formats: Vec::new(),
        ..capabilities()
    };
    assert!(matches!(
        validate_texture_binding(
            &sampled_entry,
            &texture(TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2,
            TextureAspect::All,
            1,
            &caps,
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn storage_texture_access_is_rechecked_at_bind_time() {
    // Old wgpu result: accepted without rechecking storage access; old Metal result:
    // UsageMismatch when the declared access was not advertised.
    let storage_entry = storage_texture(StorageTextureAccess::ReadOnly);
    assert!(matches!(
        validate_texture_binding(
            &storage_entry,
            &texture(TextureFormat::Rgba8Unorm, TextureUsages::STORAGE_BINDING),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2,
            TextureAspect::All,
            1,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn sampled_texture_binding_shape_is_descriptor_error() {
    // Old wgpu result: InvalidDescriptor; old Metal result: UsageMismatch for dimension, sample
    // count, or sample-class mismatches.
    let layout_entry = sampled(TextureSampleType::Float { filterable: false });
    assert!(matches!(
        validate_texture_binding(
            &layout_entry,
            &texture(TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2Array,
            TextureAspect::All,
            1,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn storage_texture_missing_usage_is_descriptor_error() {
    // Old wgpu result: InvalidDescriptor; old Metal result: UsageMismatch.
    let storage_entry = storage_texture(StorageTextureAccess::WriteOnly);
    assert!(matches!(
        validate_texture_binding(
            &storage_entry,
            &texture(TextureFormat::Rgba8Unorm, TextureUsages::COPY_SRC),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2,
            TextureAspect::All,
            1,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn storage_texture_binding_requires_one_mip() {
    // Old wgpu result: InvalidDescriptor; old Metal result: accepted multiple mips.
    let layout_entry = storage_texture(StorageTextureAccess::WriteOnly);
    assert!(matches!(
        validate_texture_binding(
            &layout_entry,
            &texture(TextureFormat::Rgba8Unorm, TextureUsages::STORAGE_BINDING),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2,
            TextureAspect::All,
            2,
            &capabilities(),
        ),
        Err(RhiError::InvalidDescriptor { .. })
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

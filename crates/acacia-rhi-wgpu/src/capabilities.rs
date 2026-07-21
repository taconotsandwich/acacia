use acacia_rhi::{
    AdapterInfo, AddressSpace, BackendId, Fact, GraphicsCapabilities, GraphicsFeatures,
    GraphicsLimitRequirements, GraphicsLimits, PowerClass, QueueCapabilities, QueueInfo, RhiError,
    RhiResult, TextureFormatCapabilities, TextureFormatFeatures, TextureFormatRequirement,
};

use crate::formats::{all_texture_formats, format_features, rhi_texture_usages, texture_format};

mod adapter;

use adapter::{device_class, driver_description};

pub(crate) fn adapter_info(
    adapter: &wgpu::Adapter,
    index: u32,
    can_present: bool,
    enabled: Option<(wgpu::Features, wgpu::Limits)>,
) -> AdapterInfo {
    let native = adapter.get_info();
    let (native_features, native_limits) = enabled
        .clone()
        .unwrap_or_else(|| (adapter.features(), adapter.limits()));
    let formats = all_texture_formats()
        .into_iter()
        .map(|format| {
            let native_format = texture_format(format);
            let native_capabilities = if enabled.is_some()
                && !native_features
                    .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
            {
                native_format.guaranteed_format_features(native_features)
            } else {
                adapter.get_texture_format_features(native_format)
            };
            let mut features = format_features(native_capabilities);
            if native_format.is_compressed() {
                features |= TextureFormatFeatures::COMPRESSED;
            }
            TextureFormatCapabilities {
                format,
                allowed_usages: rhi_texture_usages(native_capabilities.allowed_usages),
                features,
            }
        })
        .collect();
    let mut queue_capabilities =
        QueueCapabilities::GRAPHICS | QueueCapabilities::COMPUTE | QueueCapabilities::TRANSFER;
    if can_present {
        queue_capabilities |= QueueCapabilities::PRESENT;
    }
    let driver = driver_description(&native);
    AdapterInfo {
        backend: BackendId::WGPU,
        backend_adapter_index: index,
        name: native.name,
        vendor_id: (native.vendor != 0).then_some(native.vendor),
        device_id: (native.device != 0).then_some(native.device),
        driver,
        device_class: device_class(native.device_type),
        address_space: Fact::<AddressSpace>::unavailable(),
        power_class: Fact::<PowerClass>::unavailable(),
        removable: Fact::unavailable(),
        headless: if can_present {
            Fact::exact(false)
        } else {
            Fact::unavailable()
        },
        queues: vec![QueueInfo {
            family_index: 0,
            queue_count: 1,
            capabilities: queue_capabilities,
        }],
        memory_heaps: Vec::new(),
        capabilities: GraphicsCapabilities {
            features: rhi_features(native_features),
            limits: rhi_limits(&native_limits),
            formats,
            timestamp_period_picoseconds: Fact::unavailable(),
        },
    }
}

pub(crate) fn required_features(
    required: GraphicsFeatures,
    supported: wgpu::Features,
) -> RhiResult<wgpu::Features> {
    let available = rhi_features(supported);
    for (feature, name) in feature_names() {
        if required.contains(feature) && !available.contains(feature) {
            return Err(RhiError::RequiredFeatureMissing { feature: name });
        }
    }
    Ok(wgpu_features(required))
}

pub(crate) fn required_format_features(
    required: &[TextureFormatRequirement],
    adapter: &wgpu::Adapter,
    mut enabled: wgpu::Features,
) -> RhiResult<wgpu::Features> {
    let supported_features = adapter.features();
    for requirement in required {
        let native_format = texture_format(requirement.format);
        let format_features = native_format.required_features();
        if !supported_features.contains(format_features) {
            return Err(format_requirement_error(
                requirement,
                "its native format feature is unavailable",
            ));
        }
        enabled |= format_features;
        if requirement
            .required_features
            .contains(TextureFormatFeatures::STORAGE_ATOMIC)
        {
            if !supported_features.contains(wgpu::Features::TEXTURE_ATOMIC) {
                return Err(format_requirement_error(
                    requirement,
                    "atomic storage access is unavailable",
                ));
            }
            enabled |= wgpu::Features::TEXTURE_ATOMIC;
        }
        if requirement
            .required_features
            .contains(TextureFormatFeatures::FILTERABLE)
            && matches!(
                native_format,
                wgpu::TextureFormat::R32Float
                    | wgpu::TextureFormat::Rg32Float
                    | wgpu::TextureFormat::Rgba32Float
            )
        {
            if !supported_features.contains(wgpu::Features::FLOAT32_FILTERABLE) {
                return Err(format_requirement_error(
                    requirement,
                    "filtering this float format is unavailable",
                ));
            }
            enabled |= wgpu::Features::FLOAT32_FILTERABLE;
        }
        let actual = adapter.get_texture_format_features(native_format);
        let mut actual_features = format_features_from_native(native_format, actual);
        if !actual
            .allowed_usages
            .contains(texture_usages_from_requirement(requirement))
            || !actual_features.contains(requirement.required_features)
        {
            return Err(format_requirement_error(
                requirement,
                "the adapter lacks a required usage or format feature",
            ));
        }
        let guaranteed = native_format.guaranteed_format_features(enabled);
        actual_features = format_features_from_native(native_format, guaranteed);
        let needs_adapter_specific = !guaranteed
            .allowed_usages
            .contains(texture_usages_from_requirement(requirement))
            || !actual_features.contains(requirement.required_features);
        if needs_adapter_specific {
            if supported_features.contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
            {
                enabled |= wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
            } else {
                return Err(format_requirement_error(
                    requirement,
                    "the format capability cannot be enabled on the device",
                ));
            }
        }
    }
    Ok(enabled)
}

fn texture_usages_from_requirement(requirement: &TextureFormatRequirement) -> wgpu::TextureUsages {
    crate::formats::texture_usages(requirement.required_usages)
}

fn format_features_from_native(
    format: wgpu::TextureFormat,
    native: wgpu::TextureFormatFeatures,
) -> TextureFormatFeatures {
    let mut features = format_features(native);
    if format.is_compressed() {
        features |= TextureFormatFeatures::COMPRESSED;
    }
    features
}

fn format_requirement_error(
    requirement: &TextureFormatRequirement,
    reason: &'static str,
) -> RhiError {
    RhiError::DeviceRequestRejected {
        backend: BackendId::WGPU,
        reason: format!("format {:?}: {reason}", requirement.format),
    }
}

pub(crate) fn requested_limits(
    required: &GraphicsLimitRequirements,
    supported: &wgpu::Limits,
    features: wgpu::Features,
) -> RhiResult<wgpu::Limits> {
    validate_limits(required, &rhi_limits(supported))?;
    if required.max_immediate_data_size > 0 && !features.contains(wgpu::Features::IMMEDIATES) {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "IMMEDIATE_DATA",
        });
    }
    if required.max_multiview_view_count > 1 && !features.contains(wgpu::Features::MULTIVIEW) {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "MULTIVIEW",
        });
    }
    let mut limits = wgpu::Limits::downlevel_defaults().using_resolution(supported.clone());
    macro_rules! set_required {
        ($field:ident) => {
            limits.$field = limits.$field.max(required.$field);
        };
    }
    set_required!(max_texture_dimension_1d);
    set_required!(max_texture_dimension_2d);
    set_required!(max_texture_dimension_3d);
    set_required!(max_texture_array_layers);
    set_required!(max_bind_groups);
    set_required!(max_bindings_per_bind_group);
    set_required!(max_binding_array_elements_per_shader_stage);
    set_required!(max_binding_array_sampler_elements_per_shader_stage);
    set_required!(max_sampled_textures_per_shader_stage);
    set_required!(max_samplers_per_shader_stage);
    set_required!(max_storage_buffers_per_shader_stage);
    set_required!(max_storage_textures_per_shader_stage);
    set_required!(max_uniform_buffers_per_shader_stage);
    set_required!(max_dynamic_uniform_buffers_per_pipeline_layout);
    set_required!(max_dynamic_storage_buffers_per_pipeline_layout);
    limits.max_uniform_buffer_binding_size = limits
        .max_uniform_buffer_binding_size
        .max(required.max_uniform_buffer_binding_size);
    limits.max_storage_buffer_binding_size = limits
        .max_storage_buffer_binding_size
        .max(required.max_storage_buffer_binding_size);
    set_required!(max_buffer_size);
    set_required!(max_vertex_buffers);
    set_required!(max_vertex_attributes);
    set_required!(max_vertex_buffer_array_stride);
    limits.max_inter_stage_shader_variables = limits
        .max_inter_stage_shader_variables
        .max(required.max_inter_stage_shader_variables)
        .max(required.max_inter_stage_shader_components.div_ceil(4));
    set_required!(max_color_attachments);
    set_required!(max_color_attachment_bytes_per_sample);
    set_required!(max_compute_workgroup_storage_size);
    limits.max_compute_workgroup_size_x = limits
        .max_compute_workgroup_size_x
        .max(required.max_compute_workgroup_size[0]);
    limits.max_compute_workgroup_size_y = limits
        .max_compute_workgroup_size_y
        .max(required.max_compute_workgroup_size[1]);
    limits.max_compute_workgroup_size_z = limits
        .max_compute_workgroup_size_z
        .max(required.max_compute_workgroup_size[2]);
    set_required!(max_compute_invocations_per_workgroup);
    set_required!(max_compute_workgroups_per_dimension);
    set_required!(max_non_sampler_bindings);
    limits.max_bind_groups = limits.max_bind_groups.max(7).min(supported.max_bind_groups);
    if features.contains(wgpu::Features::TEXTURE_BINDING_ARRAY) {
        limits.max_sampled_textures_per_shader_stage = limits
            .max_sampled_textures_per_shader_stage
            .max(64)
            .min(supported.max_sampled_textures_per_shader_stage);
        limits.max_binding_array_elements_per_shader_stage = limits
            .max_binding_array_elements_per_shader_stage
            .max(64)
            .min(supported.max_binding_array_elements_per_shader_stage);
    }
    if features.contains(wgpu::Features::MULTIVIEW) {
        limits.max_multiview_view_count = supported
            .max_multiview_view_count
            .max(required.max_multiview_view_count);
    } else {
        limits.max_multiview_view_count = 0;
    }
    limits.min_uniform_buffer_offset_alignment = required
        .min_uniform_buffer_offset_alignment
        .unwrap_or(supported.min_uniform_buffer_offset_alignment);
    limits.min_storage_buffer_offset_alignment = required
        .min_storage_buffer_offset_alignment
        .unwrap_or(supported.min_storage_buffer_offset_alignment);
    if features.contains(wgpu::Features::IMMEDIATES) {
        limits.max_immediate_size = supported
            .max_immediate_size
            .max(required.max_immediate_data_size);
    } else {
        limits.max_immediate_size = 0;
    }
    Ok(limits)
}

pub(crate) fn rhi_features(value: wgpu::Features) -> GraphicsFeatures {
    let mut features = GraphicsFeatures::CUBE_ARRAY_TEXTURES
        | GraphicsFeatures::COMPARISON_SAMPLERS
        | GraphicsFeatures::MULTI_DRAW_INDIRECT;
    for (native, rhi) in feature_map() {
        if value.contains(native) {
            features |= rhi;
        }
    }
    let uniform_storage = wgpu::Features::UNIFORM_BUFFER_BINDING_ARRAYS
        | wgpu::Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING;
    if value.contains(uniform_storage) {
        features |= GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX;
    }
    features
}

pub(crate) fn wgpu_features(value: GraphicsFeatures) -> wgpu::Features {
    let mut features = wgpu::Features::empty();
    for (native, rhi) in feature_map() {
        if value.contains(rhi) {
            features |= native;
        }
    }
    if value.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX) {
        features |= wgpu::Features::UNIFORM_BUFFER_BINDING_ARRAYS
            | wgpu::Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING;
    }
    if value.contains(GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS) {
        features |= wgpu::Features::TIMESTAMP_QUERY;
    }
    features
}

fn feature_map() -> [(wgpu::Features, GraphicsFeatures); 22] {
    [
        (
            wgpu::Features::TIMESTAMP_QUERY,
            GraphicsFeatures::TIMESTAMP_QUERY,
        ),
        (
            wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        ),
        (wgpu::Features::MULTIVIEW, GraphicsFeatures::MULTIVIEW),
        (
            wgpu::Features::INDIRECT_FIRST_INSTANCE,
            GraphicsFeatures::INDIRECT_FIRST_INSTANCE,
        ),
        (
            wgpu::Features::MULTI_DRAW_INDIRECT_COUNT,
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
        ),
        (
            wgpu::Features::TEXTURE_BINDING_ARRAY,
            GraphicsFeatures::TEXTURE_BINDING_ARRAY,
        ),
        (
            wgpu::Features::BUFFER_BINDING_ARRAY,
            GraphicsFeatures::BUFFER_BINDING_ARRAY,
        ),
        (
            wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY,
            GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
        ),
        (
            wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY,
            GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY,
        ),
        (
            wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
            GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
        ),
        (
            wgpu::Features::DEPTH_CLIP_CONTROL,
            GraphicsFeatures::DEPTH_CLIP_CONTROL,
        ),
        (wgpu::Features::IMMEDIATES, GraphicsFeatures::IMMEDIATE_DATA),
        (
            wgpu::Features::TEXTURE_COMPRESSION_BC,
            GraphicsFeatures::TEXTURE_COMPRESSION_BC,
        ),
        (
            wgpu::Features::TEXTURE_COMPRESSION_ETC2,
            GraphicsFeatures::TEXTURE_COMPRESSION_ETC2,
        ),
        (
            wgpu::Features::TEXTURE_COMPRESSION_ASTC,
            GraphicsFeatures::TEXTURE_COMPRESSION_ASTC,
        ),
        (wgpu::Features::SHADER_F16, GraphicsFeatures::SHADER_F16),
        (
            wgpu::Features::FLOAT32_FILTERABLE,
            GraphicsFeatures::FLOAT32_FILTERABLE,
        ),
        (
            wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
            GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM,
        ),
        (
            wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        ),
        (
            wgpu::Features::ADDRESS_MODE_CLAMP_TO_ZERO,
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
        ),
        (
            wgpu::Features::ADDRESS_MODE_CLAMP_TO_BORDER,
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
        ),
        (
            wgpu::Features::DUAL_SOURCE_BLENDING,
            GraphicsFeatures::DUAL_SOURCE_BLENDING,
        ),
    ]
}

fn feature_names() -> [(GraphicsFeatures, &'static str); 26] {
    let mut names = [
        (GraphicsFeatures::TIMESTAMP_QUERY, "TIMESTAMP_QUERY"),
        (
            GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            "TIMESTAMP_QUERY_INSIDE_ENCODERS",
        ),
        (GraphicsFeatures::MULTIVIEW, "MULTIVIEW"),
        (
            GraphicsFeatures::INDIRECT_FIRST_INSTANCE,
            "INDIRECT_FIRST_INSTANCE",
        ),
        (GraphicsFeatures::MULTI_DRAW_INDIRECT, "MULTI_DRAW_INDIRECT"),
        (
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            "MULTI_DRAW_INDIRECT_COUNT",
        ),
        (
            GraphicsFeatures::TEXTURE_BINDING_ARRAY,
            "TEXTURE_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::BUFFER_BINDING_ARRAY,
            "BUFFER_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
            "STORAGE_RESOURCE_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY,
            "PARTIALLY_BOUND_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
            "SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX",
        ),
        (
            GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
            "UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX",
        ),
        (GraphicsFeatures::DEPTH_CLIP_CONTROL, "DEPTH_CLIP_CONTROL"),
        (GraphicsFeatures::IMMEDIATE_DATA, "IMMEDIATE_DATA"),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_BC,
            "TEXTURE_COMPRESSION_BC",
        ),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_ETC2,
            "TEXTURE_COMPRESSION_ETC2",
        ),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_ASTC,
            "TEXTURE_COMPRESSION_ASTC",
        ),
        (GraphicsFeatures::SHADER_F16, "SHADER_F16"),
        (GraphicsFeatures::FLOAT32_FILTERABLE, "FLOAT32_FILTERABLE"),
        (
            GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM,
            "TEXTURE_FORMAT_16BIT_NORM",
        ),
        (GraphicsFeatures::CUBE_ARRAY_TEXTURES, "CUBE_ARRAY_TEXTURES"),
        (GraphicsFeatures::COMPARISON_SAMPLERS, "COMPARISON_SAMPLERS"),
        (
            GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            "TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES",
        ),
        (
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
            "ADDRESS_MODE_CLAMP_TO_ZERO",
        ),
        (
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
            "ADDRESS_MODE_CLAMP_TO_BORDER",
        ),
        (
            GraphicsFeatures::DUAL_SOURCE_BLENDING,
            "DUAL_SOURCE_BLENDING",
        ),
    ];
    names.sort_unstable_by_key(|(feature, _)| feature.bits());
    names
}

fn rhi_limits(value: &wgpu::Limits) -> GraphicsLimits {
    GraphicsLimits {
        max_texture_dimension_1d: value.max_texture_dimension_1d,
        max_texture_dimension_2d: value.max_texture_dimension_2d,
        max_texture_dimension_3d: value.max_texture_dimension_3d,
        max_texture_array_layers: value.max_texture_array_layers,
        max_bind_groups: value.max_bind_groups,
        max_bindings_per_bind_group: value.max_bindings_per_bind_group,
        max_binding_array_elements_per_shader_stage: value
            .max_binding_array_elements_per_shader_stage,
        max_binding_array_sampler_elements_per_shader_stage: value
            .max_binding_array_sampler_elements_per_shader_stage,
        max_sampled_textures_per_shader_stage: value.max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage: value.max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage: value.max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage: value.max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage: value.max_uniform_buffers_per_shader_stage,
        max_dynamic_uniform_buffers_per_pipeline_layout: value
            .max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout: value
            .max_dynamic_storage_buffers_per_pipeline_layout,
        max_uniform_buffer_binding_size: value.max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size: value.max_storage_buffer_binding_size,
        min_uniform_buffer_offset_alignment: value.min_uniform_buffer_offset_alignment,
        min_storage_buffer_offset_alignment: value.min_storage_buffer_offset_alignment,
        max_buffer_size: value.max_buffer_size,
        max_vertex_buffers: value.max_vertex_buffers,
        max_vertex_attributes: value.max_vertex_attributes,
        max_vertex_buffer_array_stride: value.max_vertex_buffer_array_stride,
        max_inter_stage_shader_components: value.max_inter_stage_shader_variables.saturating_mul(4),
        max_inter_stage_shader_variables: value.max_inter_stage_shader_variables,
        max_color_attachments: value.max_color_attachments,
        max_color_attachment_bytes_per_sample: value.max_color_attachment_bytes_per_sample,
        max_compute_workgroup_storage_size: value.max_compute_workgroup_storage_size,
        max_compute_workgroup_size: [
            value.max_compute_workgroup_size_x,
            value.max_compute_workgroup_size_y,
            value.max_compute_workgroup_size_z,
        ],
        max_compute_invocations_per_workgroup: value.max_compute_invocations_per_workgroup,
        max_compute_workgroups_per_dimension: value.max_compute_workgroups_per_dimension,
        max_immediate_data_size: value.max_immediate_size,
        max_non_sampler_bindings: value.max_non_sampler_bindings,
        max_multiview_view_count: value.max_multiview_view_count.max(1),
    }
}

fn validate_limits(
    required: &GraphicsLimitRequirements,
    supported: &GraphicsLimits,
) -> RhiResult<()> {
    macro_rules! max_limit {
        ($field:ident) => {
            if required.$field > supported.$field {
                return Err(RhiError::LimitExceeded {
                    name: stringify!($field),
                    required: required.$field as u64,
                    supported: supported.$field as u64,
                });
            }
        };
    }
    max_limit!(max_texture_dimension_1d);
    max_limit!(max_texture_dimension_2d);
    max_limit!(max_texture_dimension_3d);
    max_limit!(max_texture_array_layers);
    max_limit!(max_bind_groups);
    max_limit!(max_bindings_per_bind_group);
    max_limit!(max_binding_array_elements_per_shader_stage);
    max_limit!(max_binding_array_sampler_elements_per_shader_stage);
    max_limit!(max_sampled_textures_per_shader_stage);
    max_limit!(max_samplers_per_shader_stage);
    max_limit!(max_storage_buffers_per_shader_stage);
    max_limit!(max_storage_textures_per_shader_stage);
    max_limit!(max_uniform_buffers_per_shader_stage);
    max_limit!(max_dynamic_uniform_buffers_per_pipeline_layout);
    max_limit!(max_dynamic_storage_buffers_per_pipeline_layout);
    max_limit!(max_uniform_buffer_binding_size);
    max_limit!(max_storage_buffer_binding_size);
    max_limit!(max_buffer_size);
    max_limit!(max_vertex_buffers);
    max_limit!(max_vertex_attributes);
    max_limit!(max_vertex_buffer_array_stride);
    max_limit!(max_inter_stage_shader_components);
    max_limit!(max_inter_stage_shader_variables);
    max_limit!(max_color_attachments);
    max_limit!(max_color_attachment_bytes_per_sample);
    max_limit!(max_compute_workgroup_storage_size);
    max_limit!(max_compute_invocations_per_workgroup);
    max_limit!(max_compute_workgroups_per_dimension);
    max_limit!(max_immediate_data_size);
    max_limit!(max_non_sampler_bindings);
    max_limit!(max_multiview_view_count);
    for axis in 0..3 {
        if required.max_compute_workgroup_size[axis] > supported.max_compute_workgroup_size[axis] {
            return Err(RhiError::LimitExceeded {
                name: "max_compute_workgroup_size",
                required: u64::from(required.max_compute_workgroup_size[axis]),
                supported: u64::from(supported.max_compute_workgroup_size[axis]),
            });
        }
    }
    for (name, required, supported) in [
        (
            "min_uniform_buffer_offset_alignment",
            required.min_uniform_buffer_offset_alignment,
            supported.min_uniform_buffer_offset_alignment,
        ),
        (
            "min_storage_buffer_offset_alignment",
            required.min_storage_buffer_offset_alignment,
            supported.min_storage_buffer_offset_alignment,
        ),
    ] {
        if let Some(required) = required {
            if supported > required {
                return Err(RhiError::LimitExceeded {
                    name,
                    required: u64::from(required),
                    supported: u64::from(supported),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;

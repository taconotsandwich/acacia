use crate::{
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RhiError, RhiResult,
    TextureFormatFeatures, TextureUsages, first_graphics_feature_name,
};

use super::{GraphicsLimitRequirements, GraphicsRequirements};

const PREFERRED_MAX_BIND_GROUPS: u32 = 4;
const PREFERRED_BINDING_ARRAY_ELEMENTS_PER_SHADER_STAGE: u32 = 64;
const UNKNOWN_GRAPHICS_FEATURE: &str = "unknown graphics feature";

impl GraphicsRequirements {
    pub fn validate_against(&self, supported: &GraphicsCapabilities) -> RhiResult<()> {
        let missing_features = self.features - supported.features;
        if !missing_features.is_empty() {
            return Err(required_feature_missing(missing_features));
        }

        validate_feature_limit_coherence(self)?;
        validate_limits(&self.limits, &supported.limits)?;

        for required in &self.formats {
            if supported.formats.iter().any(|advertised| {
                advertised.format == required.format
                    && advertised.allowed_usages.contains(required.required_usages)
                    && advertised.features.contains(required.required_features)
            }) {
                continue;
            }
            let advertised = supported
                .formats
                .iter()
                .find(|advertised| advertised.format == required.format);
            return Err(RhiError::RequiredFormatUnsupported {
                format: required.format,
                required_usages: required.required_usages,
                supported_usages: advertised.map_or(TextureUsages::empty(), |advertised| {
                    advertised.allowed_usages
                }),
                required_features: required.required_features,
                supported_features: advertised
                    .map_or(TextureFormatFeatures::empty(), |advertised| {
                        advertised.features
                    }),
            });
        }

        Ok(())
    }

    #[must_use]
    pub fn normalized_for_device_request(
        &self,
        optional_features: GraphicsFeatures,
        supported: &GraphicsCapabilities,
    ) -> Self {
        let mut normalized = self.clone();
        normalized.features |= optional_features & supported.features;
        normalized.features = feature_implication_closure(normalized.features);
        normalized.limits.max_bind_groups = with_preference(
            normalized.limits.max_bind_groups,
            PREFERRED_MAX_BIND_GROUPS,
            supported.limits.max_bind_groups,
        );
        if normalized
            .features
            .contains(GraphicsFeatures::TEXTURE_BINDING_ARRAY)
        {
            normalized.limits.max_sampled_textures_per_shader_stage = with_preference(
                normalized.limits.max_sampled_textures_per_shader_stage,
                PREFERRED_BINDING_ARRAY_ELEMENTS_PER_SHADER_STAGE,
                supported.limits.max_sampled_textures_per_shader_stage,
            );
            normalized
                .limits
                .max_binding_array_sampled_image_elements_per_shader_stage = with_preference(
                normalized
                    .limits
                    .max_binding_array_sampled_image_elements_per_shader_stage,
                PREFERRED_BINDING_ARRAY_ELEMENTS_PER_SHADER_STAGE,
                supported
                    .limits
                    .max_binding_array_sampled_image_elements_per_shader_stage,
            );
        }
        normalized
    }
}

fn required_feature_missing(feature: GraphicsFeatures) -> RhiError {
    RhiError::RequiredFeatureMissing {
        feature: first_graphics_feature_name(feature).unwrap_or(UNKNOWN_GRAPHICS_FEATURE),
    }
}

fn validate_feature_limit_coherence(required: &GraphicsRequirements) -> RhiResult<()> {
    if required.limits.max_immediate_data_size > 0
        && !required.features.contains(GraphicsFeatures::IMMEDIATE_DATA)
    {
        return Err(required_feature_missing(GraphicsFeatures::IMMEDIATE_DATA));
    }
    if required.limits.max_multiview_view_count > 1
        && !required.features.contains(GraphicsFeatures::MULTIVIEW)
    {
        return Err(required_feature_missing(GraphicsFeatures::MULTIVIEW));
    }
    Ok(())
}

fn feature_implication_closure(features: GraphicsFeatures) -> GraphicsFeatures {
    let mut closed = features;
    if closed.contains(GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS) {
        closed |= GraphicsFeatures::TIMESTAMP_QUERY;
    }
    if closed.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT) {
        closed |= GraphicsFeatures::MULTI_DRAW_INDIRECT;
    }
    closed
}

fn with_preference(hard_requirement: u32, preference: u32, support: u32) -> u32 {
    hard_requirement.max(preference.min(support))
}

pub(super) fn validate_limits(
    required: &GraphicsLimitRequirements,
    supported: &GraphicsLimits,
) -> RhiResult<()> {
    macro_rules! maximum_limits {
        ($($field:ident),+ $(,)?) => {
            $(
                if required.$field > supported.$field {
                    return Err(RhiError::LimitExceeded {
                        name: stringify!($field),
                        required: u64::from(required.$field),
                        supported: u64::from(supported.$field),
                    });
                }
            )+
        };
    }

    maximum_limits!(
        max_texture_dimension_1d,
        max_texture_dimension_2d,
        max_texture_dimension_3d,
        max_texture_array_layers,
        max_bind_groups,
        max_bindings_per_bind_group,
        max_binding_array_sampled_image_elements_per_shader_stage,
        max_binding_array_storage_image_elements_per_shader_stage,
        max_binding_array_uniform_buffer_elements_per_shader_stage,
        max_binding_array_storage_buffer_elements_per_shader_stage,
        max_binding_array_sampler_elements_per_shader_stage,
        max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage,
        max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout,
        max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size,
        max_buffer_size,
        max_vertex_buffers,
        max_vertex_attributes,
        max_vertex_buffer_array_stride,
        max_inter_stage_shader_components,
        max_inter_stage_shader_variables,
        max_color_attachments,
        max_color_attachment_bytes_per_sample,
        max_compute_workgroup_storage_size,
    );
    for axis in 0..3 {
        if required.max_compute_workgroup_size[axis] > supported.max_compute_workgroup_size[axis] {
            return Err(RhiError::LimitExceeded {
                name: "max_compute_workgroup_size",
                required: u64::from(required.max_compute_workgroup_size[axis]),
                supported: u64::from(supported.max_compute_workgroup_size[axis]),
            });
        }
    }
    maximum_limits!(
        max_compute_invocations_per_workgroup,
        max_compute_workgroups_per_dimension,
        max_immediate_data_size,
        max_non_sampler_bindings,
        max_multiview_view_count,
    );
    validate_alignment(
        "min_uniform_buffer_offset_alignment",
        required.min_uniform_buffer_offset_alignment,
        supported.min_uniform_buffer_offset_alignment,
    )?;
    validate_alignment(
        "min_storage_buffer_offset_alignment",
        required.min_storage_buffer_offset_alignment,
        supported.min_storage_buffer_offset_alignment,
    )
}

fn validate_alignment(name: &'static str, required: Option<u32>, supported: u32) -> RhiResult<()> {
    let Some(required) = required else {
        return Ok(());
    };
    if supported > required {
        return Err(RhiError::LimitExceeded {
            name,
            required: u64::from(required),
            supported: u64::from(supported),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/requirements/policy/mod.rs"]
mod tests;

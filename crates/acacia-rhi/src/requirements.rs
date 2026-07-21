use crate::{
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, TextureFormat, TextureFormatFeatures,
    TextureUsages,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphicsLimitRequirements {
    pub max_texture_dimension_1d: u32,
    pub max_texture_dimension_2d: u32,
    pub max_texture_dimension_3d: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_binding_array_elements_per_shader_stage: u32,
    pub max_binding_array_sampler_elements_per_shader_stage: u32,
    pub max_sampled_textures_per_shader_stage: u32,
    pub max_samplers_per_shader_stage: u32,
    pub max_storage_buffers_per_shader_stage: u32,
    pub max_storage_textures_per_shader_stage: u32,
    pub max_uniform_buffers_per_shader_stage: u32,
    pub max_dynamic_uniform_buffers_per_pipeline_layout: u32,
    pub max_dynamic_storage_buffers_per_pipeline_layout: u32,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub max_buffer_size: u64,
    pub max_vertex_buffers: u32,
    pub max_vertex_attributes: u32,
    pub max_vertex_buffer_array_stride: u32,
    pub max_inter_stage_shader_components: u32,
    pub max_inter_stage_shader_variables: u32,
    pub max_color_attachments: u32,
    pub max_color_attachment_bytes_per_sample: u32,
    pub max_compute_workgroup_storage_size: u32,
    pub max_compute_workgroup_size: [u32; 3],
    pub max_compute_invocations_per_workgroup: u32,
    pub max_compute_workgroups_per_dimension: u32,
    pub max_immediate_data_size: u32,
    pub max_non_sampler_bindings: u32,
    pub max_multiview_view_count: u32,
    pub min_uniform_buffer_offset_alignment: Option<u32>,
    pub min_storage_buffer_offset_alignment: Option<u32>,
}

impl GraphicsLimitRequirements {
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut result = self.clone();
        result.union_with(other);
        result
    }

    pub fn union_with(&mut self, other: &Self) {
        macro_rules! maximum {
            ($($field:ident),+ $(,)?) => {
                $(self.$field = self.$field.max(other.$field);)+
            };
        }
        maximum!(
            max_texture_dimension_1d,
            max_texture_dimension_2d,
            max_texture_dimension_3d,
            max_texture_array_layers,
            max_bind_groups,
            max_bindings_per_bind_group,
            max_binding_array_elements_per_shader_stage,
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
            max_compute_invocations_per_workgroup,
            max_compute_workgroups_per_dimension,
            max_immediate_data_size,
            max_non_sampler_bindings,
            max_multiview_view_count,
        );
        for axis in 0..3 {
            self.max_compute_workgroup_size[axis] =
                self.max_compute_workgroup_size[axis].max(other.max_compute_workgroup_size[axis]);
        }
        self.min_uniform_buffer_offset_alignment = minimum_optional(
            self.min_uniform_buffer_offset_alignment,
            other.min_uniform_buffer_offset_alignment,
        );
        self.min_storage_buffer_offset_alignment = minimum_optional(
            self.min_storage_buffer_offset_alignment,
            other.min_storage_buffer_offset_alignment,
        );
    }

    #[must_use]
    pub fn is_satisfied_by(&self, supported: &GraphicsLimits) -> bool {
        macro_rules! maximum {
            ($($field:ident),+ $(,)?) => {
                $(self.$field <= supported.$field)&&+
            };
        }
        maximum!(
            max_texture_dimension_1d,
            max_texture_dimension_2d,
            max_texture_dimension_3d,
            max_texture_array_layers,
            max_bind_groups,
            max_bindings_per_bind_group,
            max_binding_array_elements_per_shader_stage,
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
            max_compute_invocations_per_workgroup,
            max_compute_workgroups_per_dimension,
            max_immediate_data_size,
            max_non_sampler_bindings,
            max_multiview_view_count,
        ) && self
            .max_compute_workgroup_size
            .iter()
            .zip(supported.max_compute_workgroup_size)
            .all(|(required, supported)| *required <= supported)
            && self
                .min_uniform_buffer_offset_alignment
                .is_none_or(|required| supported.min_uniform_buffer_offset_alignment <= required)
            && self
                .min_storage_buffer_offset_alignment
                .is_none_or(|required| supported.min_storage_buffer_offset_alignment <= required)
    }
}

const fn minimum_optional(left: Option<u32>, right: Option<u32>) -> Option<u32> {
    match (left, right) {
        (Some(left), Some(right)) => Some(if left < right { left } else { right }),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureFormatRequirement {
    pub format: TextureFormat,
    pub required_usages: TextureUsages,
    pub required_features: TextureFormatFeatures,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphicsRequirements {
    pub features: GraphicsFeatures,
    pub limits: GraphicsLimitRequirements,
    pub formats: Vec<TextureFormatRequirement>,
}

impl GraphicsRequirements {
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut result = self.clone();
        result.features |= other.features;
        result.limits.union_with(&other.limits);
        for requirement in &other.formats {
            if let Some(existing) = result
                .formats
                .iter_mut()
                .find(|existing| existing.format == requirement.format)
            {
                existing.required_usages |= requirement.required_usages;
                existing.required_features |= requirement.required_features;
            } else {
                result.formats.push(*requirement);
            }
        }
        result.formats.sort_by_key(|requirement| requirement.format);
        result
    }

    #[must_use]
    pub fn is_satisfied_by(&self, capabilities: &GraphicsCapabilities) -> bool {
        capabilities.features.contains(self.features)
            && self.limits.is_satisfied_by(&capabilities.limits)
            && self.formats.iter().all(|required| {
                capabilities.formats.iter().any(|supported| {
                    supported.format == required.format
                        && supported.allowed_usages.contains(required.required_usages)
                        && supported.features.contains(required.required_features)
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, TextureFormat,
        TextureFormatCapabilities, TextureFormatFeatures, TextureUsages,
    };

    use super::{GraphicsLimitRequirements, GraphicsRequirements, TextureFormatRequirement};

    fn capabilities() -> GraphicsCapabilities {
        GraphicsCapabilities {
            features: GraphicsFeatures::SHADER_F16,
            limits: GraphicsLimits::default(),
            formats: vec![TextureFormatCapabilities {
                format: TextureFormat::Rgba8Unorm,
                allowed_usages: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                features: TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::BLENDABLE,
            }],
            timestamp_period_picoseconds: Fact::unavailable(),
        }
    }

    #[test]
    fn empty_requirements_do_not_request_capability_defaults() {
        let requirements = GraphicsRequirements::default();
        assert!(requirements.is_satisfied_by(&capabilities()));
        assert_eq!(requirements.limits, GraphicsLimitRequirements::default());
    }

    #[test]
    fn union_uses_requirement_semantics() {
        let left = GraphicsRequirements {
            features: GraphicsFeatures::SHADER_F16,
            limits: GraphicsLimitRequirements {
                max_bind_groups: 2,
                min_uniform_buffer_offset_alignment: Some(256),
                ..GraphicsLimitRequirements::default()
            },
            formats: vec![TextureFormatRequirement {
                format: TextureFormat::Rgba8Unorm,
                required_usages: TextureUsages::TEXTURE_BINDING,
                required_features: TextureFormatFeatures::FILTERABLE,
            }],
        };
        let right = GraphicsRequirements {
            features: GraphicsFeatures::IMMEDIATE_DATA,
            limits: GraphicsLimitRequirements {
                max_bind_groups: 3,
                min_uniform_buffer_offset_alignment: Some(128),
                ..GraphicsLimitRequirements::default()
            },
            formats: vec![TextureFormatRequirement {
                format: TextureFormat::Rgba8Unorm,
                required_usages: TextureUsages::RENDER_ATTACHMENT,
                required_features: TextureFormatFeatures::BLENDABLE,
            }],
        };
        let union = left.union(&right);
        assert_eq!(union.limits.max_bind_groups, 3);
        assert_eq!(union.limits.min_uniform_buffer_offset_alignment, Some(128));
        assert!(union
            .features
            .contains(GraphicsFeatures::SHADER_F16 | GraphicsFeatures::IMMEDIATE_DATA));
        assert_eq!(union.formats.len(), 1);
        assert!(union.formats[0]
            .required_usages
            .contains(TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT));
    }

    #[test]
    fn satisfaction_checks_features_limits_and_formats() {
        let required = GraphicsRequirements {
            features: GraphicsFeatures::SHADER_F16,
            limits: GraphicsLimitRequirements {
                max_bind_groups: 4,
                ..GraphicsLimitRequirements::default()
            },
            formats: vec![TextureFormatRequirement {
                format: TextureFormat::Rgba8Unorm,
                required_usages: TextureUsages::RENDER_ATTACHMENT,
                required_features: TextureFormatFeatures::BLENDABLE,
            }],
        };
        assert!(required.is_satisfied_by(&capabilities()));
        let mut impossible = required;
        impossible.limits.max_bind_groups = 5;
        assert!(!impossible.is_satisfied_by(&capabilities()));
    }
}

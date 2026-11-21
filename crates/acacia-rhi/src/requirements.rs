use crate::{
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, TextureFormat, TextureFormatFeatures,
    TextureUsages,
};

mod policy;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphicsLimitRequirements {
    pub max_texture_dimension_1d: u32,
    pub max_texture_dimension_2d: u32,
    pub max_texture_dimension_3d: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_binding_array_sampled_image_elements_per_shader_stage: u32,
    pub max_binding_array_storage_image_elements_per_shader_stage: u32,
    pub max_binding_array_uniform_buffer_elements_per_shader_stage: u32,
    pub max_binding_array_storage_buffer_elements_per_shader_stage: u32,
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
        policy::validate_limits(self, supported).is_ok()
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
    pub fn is_satisfied_by(&self, supported: &GraphicsCapabilities) -> bool {
        self.validate_against(supported).is_ok()
    }
}

#[cfg(test)]
#[path = "tests/requirements/mod.rs"]
mod tests;

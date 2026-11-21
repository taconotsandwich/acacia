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
            max_binding_array_sampled_image_elements_per_shader_stage: 200,
            max_binding_array_storage_buffer_elements_per_shader_stage: 8,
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
            max_binding_array_storage_image_elements_per_shader_stage: 16,
            max_binding_array_uniform_buffer_elements_per_shader_stage: 32,
            max_binding_array_sampler_elements_per_shader_stage: 64,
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
    assert_eq!(
        union
            .limits
            .max_binding_array_sampled_image_elements_per_shader_stage,
        200
    );
    assert_eq!(
        union
            .limits
            .max_binding_array_storage_image_elements_per_shader_stage,
        16
    );
    assert_eq!(
        union
            .limits
            .max_binding_array_uniform_buffer_elements_per_shader_stage,
        32
    );
    assert_eq!(
        union
            .limits
            .max_binding_array_storage_buffer_elements_per_shader_stage,
        8
    );
    assert_eq!(
        union
            .limits
            .max_binding_array_sampler_elements_per_shader_stage,
        64
    );

    assert_eq!(union.limits.min_uniform_buffer_offset_alignment, Some(128));
    assert!(
        union
            .features
            .contains(GraphicsFeatures::SHADER_F16 | GraphicsFeatures::IMMEDIATE_DATA)
    );
    assert_eq!(union.formats.len(), 1);
    assert!(
        union.formats[0]
            .required_usages
            .contains(TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT)
    );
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

use crate::{
    first_graphics_feature_name, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RhiError,
    RhiResult, TextureFormatFeatures, TextureUsages,
};

use super::{GraphicsLimitRequirements, GraphicsRequirements};

const PREFERRED_MAX_BIND_GROUPS: u32 = 7;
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
                .max_binding_array_elements_per_shader_stage = with_preference(
                normalized
                    .limits
                    .max_binding_array_elements_per_shader_stage,
                PREFERRED_BINDING_ARRAY_ELEMENTS_PER_SHADER_STAGE,
                supported.limits.max_binding_array_elements_per_shader_stage,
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
mod tests {
    use crate::{
        Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RhiError, TextureFormat,
        TextureFormatCapabilities, TextureFormatFeatures, TextureUsages,
    };

    use super::super::{GraphicsLimitRequirements, GraphicsRequirements, TextureFormatRequirement};

    fn capabilities() -> GraphicsCapabilities {
        GraphicsCapabilities {
            features: GraphicsFeatures::SHADER_F16,
            limits: GraphicsLimits::default(),
            formats: vec![TextureFormatCapabilities {
                format: TextureFormat::Rgba8Unorm,
                allowed_usages: TextureUsages::TEXTURE_BINDING,
                features: TextureFormatFeatures::FILTERABLE,
            }],
            timestamp_period_picoseconds: Fact::unavailable(),
        }
    }

    fn satisfied_requirements() -> GraphicsRequirements {
        GraphicsRequirements {
            features: GraphicsFeatures::SHADER_F16,
            limits: GraphicsLimitRequirements {
                max_bind_groups: 4,
                ..GraphicsLimitRequirements::default()
            },
            formats: vec![TextureFormatRequirement {
                format: TextureFormat::Rgba8Unorm,
                required_usages: TextureUsages::TEXTURE_BINDING,
                required_features: TextureFormatFeatures::FILTERABLE,
            }],
        }
    }

    #[test]
    fn validate_against_accepts_satisfied_requirements() {
        assert!(satisfied_requirements()
            .validate_against(&capabilities())
            .is_ok());
    }

    #[test]
    fn validate_against_reports_missing_feature() {
        let mut requirements = satisfied_requirements();
        requirements.features |= GraphicsFeatures::MULTIVIEW;
        let error = requirements.validate_against(&capabilities()).unwrap_err();
        assert!(matches!(
            error,
            RhiError::RequiredFeatureMissing {
                feature: "MULTIVIEW"
            }
        ));
    }

    #[test]
    fn validate_against_uses_canonical_error_precedence() {
        let supported = capabilities();

        let mut feature_before_coherence = satisfied_requirements();
        feature_before_coherence.features |= GraphicsFeatures::MULTIVIEW;
        feature_before_coherence.limits.max_immediate_data_size = 1;
        assert!(matches!(
            feature_before_coherence.validate_against(&supported),
            Err(RhiError::RequiredFeatureMissing {
                feature: "MULTIVIEW"
            })
        ));

        let mut coherence_before_limit = satisfied_requirements();
        coherence_before_limit.limits.max_immediate_data_size = 1;
        coherence_before_limit.limits.max_bind_groups = 5;
        assert!(matches!(
            coherence_before_limit.validate_against(&supported),
            Err(RhiError::RequiredFeatureMissing {
                feature: "IMMEDIATE_DATA"
            })
        ));

        let mut limit_before_format = satisfied_requirements();
        limit_before_format.limits.max_bind_groups = 5;
        limit_before_format.formats[0].required_usages |= TextureUsages::RENDER_ATTACHMENT;
        assert!(matches!(
            limit_before_format.validate_against(&supported),
            Err(RhiError::LimitExceeded {
                name: "max_bind_groups",
                ..
            })
        ));
    }

    #[test]
    fn validate_against_rejects_immediate_data_limit_without_feature() {
        let mut supported = capabilities();
        supported.limits.max_immediate_data_size = 4;
        let mut requirements = satisfied_requirements();
        requirements.limits.max_immediate_data_size = 4;

        assert!(matches!(
            requirements.validate_against(&supported),
            Err(RhiError::RequiredFeatureMissing {
                feature: "IMMEDIATE_DATA"
            })
        ));
    }

    #[test]
    fn validate_against_rejects_multiview_limit_without_feature() {
        let mut supported = capabilities();
        supported.limits.max_multiview_view_count = 2;
        let mut requirements = satisfied_requirements();
        requirements.limits.max_multiview_view_count = 2;

        assert!(matches!(
            requirements.validate_against(&supported),
            Err(RhiError::RequiredFeatureMissing {
                feature: "MULTIVIEW"
            })
        ));
    }

    #[test]
    fn validate_against_reports_exceeded_limit() {
        let mut requirements = satisfied_requirements();
        requirements.limits.max_bind_groups = 5;
        let error = requirements.validate_against(&capabilities()).unwrap_err();
        assert!(matches!(
            error,
            RhiError::LimitExceeded {
                name: "max_bind_groups",
                required: 5,
                supported: 4,
            }
        ));
    }

    #[test]
    fn validate_against_reports_limits_in_declaration_order() {
        let mut requirements = satisfied_requirements();
        requirements.limits.max_compute_workgroup_size[0] = 257;
        requirements.limits.max_compute_invocations_per_workgroup = 257;

        assert!(matches!(
            requirements.validate_against(&capabilities()),
            Err(RhiError::LimitExceeded {
                name: "max_compute_workgroup_size",
                ..
            })
        ));
    }

    #[test]
    fn minimum_alignment_error_message_describes_unsatisfied_requirement() {
        let mut requirements = satisfied_requirements();
        requirements.limits.min_uniform_buffer_offset_alignment = Some(128);
        let error = requirements.validate_against(&capabilities()).unwrap_err();

        assert_eq!(
            error.to_string(),
            "required graphics limit min_uniform_buffer_offset_alignment=128 is not satisfied by supported value 256"
        );
    }

    #[test]
    fn validate_against_reports_unsupported_format() {
        let mut requirements = satisfied_requirements();
        requirements.formats[0].required_usages |= TextureUsages::RENDER_ATTACHMENT;
        requirements.formats[0].required_features |= TextureFormatFeatures::BLENDABLE;
        let error = requirements.validate_against(&capabilities()).unwrap_err();
        match error {
            RhiError::RequiredFormatUnsupported {
                format,
                required_usages,
                supported_usages,
                required_features,
                supported_features,
            } => {
                assert_eq!(format, TextureFormat::Rgba8Unorm);
                assert_eq!(
                    required_usages,
                    TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT
                );
                assert_eq!(supported_usages, TextureUsages::TEXTURE_BINDING);
                assert_eq!(
                    required_features,
                    TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::BLENDABLE
                );
                assert_eq!(supported_features, TextureFormatFeatures::FILTERABLE);
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn validate_against_reports_unadvertised_format_with_empty_support() {
        let mut supported = capabilities();
        supported.formats.clear();
        let error = satisfied_requirements()
            .validate_against(&supported)
            .unwrap_err();
        match error {
            RhiError::RequiredFormatUnsupported {
                supported_usages,
                supported_features,
                ..
            } => {
                assert!(supported_usages.is_empty());
                assert!(supported_features.is_empty());
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn is_satisfied_by_agrees_with_validate_against() {
        let satisfied = satisfied_requirements();
        let mut missing_feature = satisfied.clone();
        missing_feature.features |= GraphicsFeatures::MULTIVIEW;
        let mut exceeded_limit = satisfied.clone();
        exceeded_limit.limits.max_bind_groups = 5;
        let mut unsupported_format = satisfied.clone();
        unsupported_format.formats[0].required_features |= TextureFormatFeatures::BLENDABLE;

        let supported = capabilities();
        for requirements in [
            satisfied,
            missing_feature,
            exceeded_limit,
            unsupported_format,
        ] {
            assert_eq!(
                requirements.is_satisfied_by(&supported),
                requirements.validate_against(&supported).is_ok()
            );
        }
    }

    #[test]
    fn normalization_raises_limit_to_preference() {
        let mut supported = capabilities();
        supported.limits.max_bind_groups = 8;
        let requirements = GraphicsRequirements {
            limits: GraphicsLimitRequirements {
                max_bind_groups: 4,
                ..GraphicsLimitRequirements::default()
            },
            ..GraphicsRequirements::default()
        };
        let normalized =
            requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);
        assert_eq!(normalized.limits.max_bind_groups, 7);
    }

    #[test]
    fn normalization_clamps_preference_not_hard_requirement() {
        let mut supported = capabilities();
        supported.limits.max_bind_groups = 5;
        let requirements = GraphicsRequirements {
            limits: GraphicsLimitRequirements {
                max_bind_groups: 4,
                ..GraphicsLimitRequirements::default()
            },
            ..GraphicsRequirements::default()
        };
        let normalized =
            requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);
        assert_eq!(normalized.limits.max_bind_groups, 5);
    }

    #[test]
    fn normalization_selects_implied_features() {
        let implications = [
            (
                GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
                GraphicsFeatures::TIMESTAMP_QUERY,
            ),
            (
                GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
                GraphicsFeatures::MULTI_DRAW_INDIRECT,
            ),
        ];

        for (dependent, implied) in implications {
            let mut supported = capabilities();
            supported.features = dependent | implied;
            let requirements = GraphicsRequirements {
                features: dependent,
                ..GraphicsRequirements::default()
            };
            let normalized =
                requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);

            assert!(normalized.features.contains(dependent | implied));
        }
    }

    #[test]
    fn normalization_rejects_dependent_feature_without_advertised_base() {
        let implications = [
            (
                GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
                GraphicsFeatures::TIMESTAMP_QUERY,
                "TIMESTAMP_QUERY",
            ),
            (
                GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
                GraphicsFeatures::MULTI_DRAW_INDIRECT,
                "MULTI_DRAW_INDIRECT",
            ),
        ];

        for (dependent, implied, implied_name) in implications {
            let mut supported = capabilities();
            supported.features = dependent;
            let requirements = GraphicsRequirements {
                features: dependent,
                ..GraphicsRequirements::default()
            };
            let normalized =
                requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);

            assert!(normalized.features.contains(implied));
            assert!(matches!(
                normalized.validate_against(&supported),
                Err(RhiError::RequiredFeatureMissing { feature }) if feature == implied_name
            ));
        }
    }

    #[test]
    fn impossible_hard_requirement_survives_normalization_and_is_rejected() {
        let mut supported = capabilities();
        supported.limits.max_bind_groups = 5;
        let requirements = GraphicsRequirements {
            limits: GraphicsLimitRequirements {
                max_bind_groups: 8,
                ..GraphicsLimitRequirements::default()
            },
            ..GraphicsRequirements::default()
        };

        // The hard requirement must survive preference clamping so validation can reject it.
        let normalized =
            requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);
        assert_eq!(normalized.limits.max_bind_groups, 8);
        assert!(matches!(
            normalized.validate_against(&supported),
            Err(RhiError::LimitExceeded {
                name: "max_bind_groups",
                required: 8,
                supported: 5,
            })
        ));
    }

    #[test]
    fn binding_array_preference_remains_texture_feature_gated() {
        let mut supported = capabilities();
        supported.features =
            GraphicsFeatures::TEXTURE_BINDING_ARRAY | GraphicsFeatures::BUFFER_BINDING_ARRAY;
        supported.limits.max_sampled_textures_per_shader_stage = 128;
        supported.limits.max_binding_array_elements_per_shader_stage = 128;
        let requirements = GraphicsRequirements::default();

        let buffer_only = requirements
            .normalized_for_device_request(GraphicsFeatures::BUFFER_BINDING_ARRAY, &supported);
        assert_eq!(buffer_only.limits.max_sampled_textures_per_shader_stage, 0);
        assert_eq!(
            buffer_only
                .limits
                .max_binding_array_elements_per_shader_stage,
            0
        );

        let texture = requirements
            .normalized_for_device_request(GraphicsFeatures::TEXTURE_BINDING_ARRAY, &supported);
        assert_eq!(texture.limits.max_sampled_textures_per_shader_stage, 64);
        assert_eq!(
            texture.limits.max_binding_array_elements_per_shader_stage,
            64
        );
    }
}

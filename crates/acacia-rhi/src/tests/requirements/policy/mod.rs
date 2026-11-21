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
    assert!(
        satisfied_requirements()
            .validate_against(&capabilities())
            .is_ok()
    );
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
fn normalization_uses_four_groups_on_more_capable_adapters() {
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
    assert_eq!(normalized.limits.max_bind_groups, 4);
}

#[test]
fn normalization_clamps_preference_not_hard_requirement() {
    let mut supported = capabilities();
    supported.limits.max_bind_groups = 2;
    let requirements = GraphicsRequirements {
        limits: GraphicsLimitRequirements {
            max_bind_groups: 0,
            ..GraphicsLimitRequirements::default()
        },
        ..GraphicsRequirements::default()
    };
    let normalized =
        requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);
    assert_eq!(normalized.limits.max_bind_groups, 2);
}

#[test]
fn normalization_preserves_an_explicit_larger_group_requirement() {
    let mut supported = capabilities();
    supported.limits.max_bind_groups = 8;
    let mut requirements = GraphicsRequirements::default();
    requirements.limits.max_bind_groups = 6;
    let normalized =
        requirements.normalized_for_device_request(GraphicsFeatures::empty(), &supported);
    assert_eq!(normalized.limits.max_bind_groups, 6);
    normalized.validate_against(&supported).unwrap();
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
    supported
        .limits
        .max_binding_array_sampled_image_elements_per_shader_stage = 128;
    let requirements = GraphicsRequirements::default();

    let buffer_only = requirements
        .normalized_for_device_request(GraphicsFeatures::BUFFER_BINDING_ARRAY, &supported);
    assert_eq!(buffer_only.limits.max_sampled_textures_per_shader_stage, 0);
    assert_eq!(
        buffer_only
            .limits
            .max_binding_array_sampled_image_elements_per_shader_stage,
        0
    );

    let texture = requirements
        .normalized_for_device_request(GraphicsFeatures::TEXTURE_BINDING_ARRAY, &supported);
    assert_eq!(texture.limits.max_sampled_textures_per_shader_stage, 64);
    assert_eq!(
        texture
            .limits
            .max_binding_array_sampled_image_elements_per_shader_stage,
        64
    );
}

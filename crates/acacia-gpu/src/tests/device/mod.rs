use super::*;
use crate::test_helpers::backend::Fixture;
use acacia_rhi::Fact;

type FeatureQuery = fn(&GpuDevice) -> bool;

#[test]
fn each_feature_query_answers_from_the_adapter_features() {
    let queries: [(GraphicsFeatures, FeatureQuery); 6] = [
        (GraphicsFeatures::TIMESTAMP_QUERY, GpuDevice::supports_timestamp_queries),
        (GraphicsFeatures::MULTIVIEW, GpuDevice::supports_multiview),
        (GraphicsFeatures::SHADER_F16, GpuDevice::supports_f16),
        (
            GraphicsFeatures::MULTI_DRAW_INDIRECT,
            GpuDevice::supports_multi_draw_indirect,
        ),
        // An adapter offers counted indirect draws only beside indirect draws.
        (
            GraphicsFeatures::MULTI_DRAW_INDIRECT | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            GpuDevice::supports_multi_draw_indirect_count,
        ),
        (
            GraphicsFeatures::CUBE_ARRAY_TEXTURES | GraphicsFeatures::COMPARISON_SAMPLERS,
            GpuDevice::supports_cube_array_shadows,
        ),
    ];
    let without = Fixture::with_capabilities(GraphicsFeatures::empty(), Fact::unavailable());
    for (features, supports) in queries {
        let with = Fixture::with_capabilities(features, Fact::unavailable());
        assert!(supports(&with.gpu), "{features:?} is on the adapter");
        assert!(!supports(&without.gpu), "{features:?} is not on the adapter");
    }
}

#[test]
fn cube_array_shadows_need_both_cube_arrays_and_comparison_samplers() {
    for features in [
        GraphicsFeatures::CUBE_ARRAY_TEXTURES,
        GraphicsFeatures::COMPARISON_SAMPLERS,
    ] {
        let fixture = Fixture::with_capabilities(features, Fact::unavailable());
        assert!(!fixture.gpu.supports_cube_array_shadows(), "{features:?} alone");
    }
}

#[test]
fn video_decode_support_is_what_the_backend_reports() {
    let fixture = Fixture::new();
    for (fact, expected) in [
        (Fact::exact(true), Some(true)),
        (Fact::exact(false), Some(false)),
        (Fact::unavailable(), None),
    ] {
        fixture.raw.state().video_decode = Some(fact);
        assert_eq!(
            fixture
                .gpu
                .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
                .unwrap(),
            expected
        );
    }
}

#[test]
fn limits_returns_the_adapters_reported_limits() {
    let limits = GraphicsLimits {
        max_texture_dimension_2d: 16_384,
        min_uniform_buffer_offset_alignment: 64,
        max_buffer_size: 1024 << 20,
        max_multiview_view_count: 6,
        ..GraphicsLimits::default()
    };
    let fixture = Fixture::with_limits(limits.clone());
    assert_eq!(fixture.gpu.limits(), &limits);
}

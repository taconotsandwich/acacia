use super::*;

fn capable() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::all(),
        limits: acacia_gpu::GraphicsLimits {
            max_binding_array_sampled_image_elements_per_shader_stage: 64,
            max_sampled_textures_per_shader_stage: 64,
            ..Default::default()
        },
        formats: Vec::new(),
        timestamp_period_picoseconds: acacia_gpu::Fact::unavailable(),
    }
}

#[test]
fn bindless_rows_require_their_actual_features_and_array_capacity() {
    assert_eq!(
        bindless_capabilities(&capable()),
        CapabilityPreflight::Ready
    );
    for textures in [false, true] {
        let mut capabilities = capable();
        if textures {
            capabilities.limits.max_sampled_textures_per_shader_stage = 16;
        } else {
            capabilities
                .limits
                .max_binding_array_sampled_image_elements_per_shader_stage = 16;
        }
        let CapabilityPreflight::Unavailable(reason) = bindless_capabilities(&capabilities) else {
            panic!("an undersized array must leave the GPU row unavailable");
        };
        assert!(reason.contains("requires 64"));
        assert!(reason.contains("=16"));
    }
    for feature in [
        GraphicsFeatures::TEXTURE_BINDING_ARRAY,
        GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
        GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY,
    ] {
        let mut capabilities = capable();
        capabilities.features.remove(feature);
        assert!(matches!(
            bindless_capabilities(&capabilities),
            CapabilityPreflight::Unavailable(_)
        ));
    }
}

#[test]
fn adapter_open_failures_keep_their_existing_probe_classification() {
    for class in [
        GpuProbeFailureClass::AdapterUnavailable,
        GpuProbeFailureClass::DeviceRequestFailed,
    ] {
        let failure = GpuProbeFailure::new(class, "fixture failure");
        assert_eq!(
            bindless_preflight(Err(failure.clone())),
            classify_gpu_adapter(Err(failure))
        );
    }
}

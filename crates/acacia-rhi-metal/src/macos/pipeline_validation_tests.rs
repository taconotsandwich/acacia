use acacia_rhi::{
    Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RhiError, ShaderEntryPointId,
    ShaderStage,
};

use super::validate_immediate_size;
use crate::MetalEntryPointAbi;

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn assert_limit(error: RhiError, name: &'static str, required: u64, supported: u64) {
    match error {
        RhiError::LimitExceeded {
            name: actual_name,
            required: actual_required,
            supported: actual_supported,
        } => {
            assert_eq!(actual_name, name);
            assert_eq!(actual_required, required);
            assert_eq!(actual_supported, supported);
        }
        other => panic!("expected {name} LimitExceeded, got {other:?}"),
    }
}

fn immediate_abi(size: Option<u32>) -> MetalEntryPointAbi {
    MetalEntryPointAbi {
        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
        entry_point: "compute_main".to_string(),
        function_name: "compute_main_0".to_string(),
        stage: ShaderStage::Compute,
        workgroup_size: Some([1; 3]),
        workgroup_memory_size: 0,
        threadgroup_memory_lengths: Vec::new(),
        immediate_data_size: size,
        sizes_buffer_slot: None,
        immediates_buffer_slot: size.map(|_| 0),
        bindings: Vec::new(),
        sized_bindings: Vec::new(),
        buffer_binding_requirements: Vec::new(),
        function_constant_ids: Vec::new(),
        baked_constants: Vec::new(),
    }
}

#[test]
fn immediate_data_limit_is_typed_without_changing_abi_coherence() {
    let mut capabilities = capabilities();
    capabilities.limits.max_immediate_data_size = 4;
    let error = validate_immediate_size(8, &capabilities, &immediate_abi(Some(8))).unwrap_err();
    assert_limit(error, "max_immediate_data_size", 8, 4);
}

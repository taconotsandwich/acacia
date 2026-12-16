use acacia_rhi::{
    DescriptorValidationError, Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RhiError, ShaderAbiEntry,
    ShaderEntryPointId, ShaderStage,
};

use super::validate_immediate_size;
use crate::MetalEntryPointExtension;

fn capabilities(max_immediate_data_size: u32) -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits {
            max_immediate_data_size,
            ..GraphicsLimits::default()
        },
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn assert_invalid(error: RhiError, expected_reason: DescriptorValidationError) {
    match error {
        RhiError::InvalidDescriptor { object, reason } => {
            assert_eq!(object, "pipeline");
            assert_eq!(reason, expected_reason);
        }
        other => panic!("expected pipeline InvalidDescriptor, got {other:?}"),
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

fn immediate_abi(size: Option<u32>) -> ShaderAbiEntry<MetalEntryPointExtension> {
    ShaderAbiEntry {
        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
        stage: ShaderStage::Compute,
        emitted_symbol: "compute_main_0".to_string(),
        extension: MetalEntryPointExtension {
            logical_entry_point: "compute_main".to_string(),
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
        },
    }
}

#[test]
fn immediate_data_limit_is_typed_without_changing_abi_coherence() {
    let capabilities = capabilities(4);
    let abi = immediate_abi(Some(8));
    let error = validate_immediate_size(8, &capabilities, &[&abi]).unwrap_err();
    assert_limit(error, "max_immediate_data_size", 8, 4);
}

#[test]
fn misaligned_immediate_size_is_reported_before_the_abi_requirement() {
    let capabilities = capabilities(16);
    let abi = immediate_abi(Some(16));

    let error = validate_immediate_size(6, &capabilities, &[&abi]).unwrap_err();
    assert_invalid(
        error,
        DescriptorValidationError::ImmediateDataSizeMisaligned { size: 6, alignment: 4 },
    );
}

#[test]
fn non_declaring_entry_does_not_constrain_pipeline_immediate_size() {
    let capabilities = capabilities(16);
    let declaring = immediate_abi(Some(16));
    let non_declaring = immediate_abi(None);

    // Metal previously rejected this because it required every entry to match exactly.
    validate_immediate_size(16, &capabilities, &[&declaring, &non_declaring]).unwrap();
}

#[test]
fn declaring_entries_with_different_immediate_sizes_are_rejected() {
    let capabilities = capabilities(32);
    let first = immediate_abi(Some(16));
    let second = immediate_abi(Some(32));

    let error = validate_immediate_size(16, &capabilities, &[&first, &second]).unwrap_err();
    assert_invalid(
        error,
        DescriptorValidationError::IncompatibleStageImmediateDataSizes { first: 16, second: 32 },
    );
}

#[test]
fn pipeline_immediate_size_must_be_zero_when_no_entry_declares_it() {
    let capabilities = capabilities(16);
    let first = immediate_abi(None);
    let second = immediate_abi(None);

    validate_immediate_size(0, &capabilities, &[&first, &second]).unwrap();
    let error = validate_immediate_size(16, &capabilities, &[&first, &second]).unwrap_err();
    assert_invalid(
        error,
        DescriptorValidationError::ImmediateDataSizeMismatch {
            actual: 16,
            expected: 0,
        },
    );
}

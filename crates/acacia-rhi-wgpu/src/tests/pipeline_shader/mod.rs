use acacia_rhi::{
    Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, PipelineConstantType, ShaderAbiCore, ShaderAbiEntry,
    ShaderEntryPointId,
};

use super::*;
use crate::{WgpuBackendAbi, WgpuOverrideMap};

fn metadata() -> ShaderMetadata {
    ShaderMetadata {
        abi: WgpuBackendAbi {
            shader: ShaderAbiCore {
                interface_digest: [1; 32],
                entry_points: vec![ShaderAbiEntry {
                    id: ShaderEntryPointId::new(2, 3).unwrap(),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "emitted_compute".to_string(),
                    extension: (),
                }],
            },
            overrides: vec![WgpuOverrideMap {
                logical_id: 7,
                emitted_name: "emitted_count".to_string(),
            }],
            immediate_data_size: 16,
            immediate_stages: ShaderStages::COMPUTE,
        },
        override_types: vec![PipelineConstantType::U32],
        entry_interfaces: vec![ShaderEntryInterface {
            bindings: Vec::new(),
            sampling_pairs: Vec::new(),
            workgroup_size: [1, 1, 1],
            workgroup_memory_size: 0,
        }],
    }
}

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

#[test]
fn resolves_logical_entry_and_override_ids() {
    let metadata = metadata();
    let prepared = prepare_shader_stage(
        "compute pipeline",
        &metadata,
        ShaderEntryPointId::new(2, 3).unwrap(),
        ShaderStage::Compute,
        &[PipelineConstant {
            id: 7,
            value: PipelineConstantValue::U32(11),
        }],
    )
    .unwrap();
    assert_eq!(prepared.entry_point, "emitted_compute");
    assert_eq!(prepared.constants(), [("emitted_count", 11.0)]);
}

#[test]
fn rejects_unknown_duplicate_and_mistyped_constants() {
    let metadata = metadata();
    let id = ShaderEntryPointId::new(2, 3).unwrap();
    assert!(prepare_shader_stage("compute pipeline", &metadata, id, ShaderStage::Vertex, &[]).is_err());
    assert!(
        prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[PipelineConstant {
                id: 8,
                value: PipelineConstantValue::U32(1),
            }]
        )
        .is_err()
    );
    assert!(
        prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[PipelineConstant {
                id: 7,
                value: PipelineConstantValue::I32(1),
            }]
        )
        .is_err()
    );
    let duplicate = PipelineConstant {
        id: 7,
        value: PipelineConstantValue::U32(1),
    };
    assert!(
        prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[duplicate, duplicate]
        )
        .is_err()
    );
}

#[test]
fn immediate_size_is_derived_from_selected_stages() {
    let metadata = metadata();
    let capabilities = capabilities(128);
    assert_eq!(
        validate_immediate_size(
            "compute pipeline",
            16,
            &capabilities,
            &[(&metadata, ShaderStage::Compute)]
        )
        .unwrap(),
        16
    );
    assert!(
        validate_immediate_size(
            "compute pipeline",
            0,
            &capabilities,
            &[(&metadata, ShaderStage::Compute)]
        )
        .is_err()
    );
    assert_eq!(
        validate_immediate_size("render pipeline", 0, &capabilities, &[(&metadata, ShaderStage::Vertex)]).unwrap(),
        0
    );
}

#[test]
fn immediate_data_limit_uses_capabilities_and_the_typed_error() {
    // Old wgpu: typed limit from a scalar native maximum; old Metal: ABI-shaped InvalidDescriptor for the declared-limit excess.
    let metadata = metadata();
    let capabilities = capabilities(8);
    let error = validate_immediate_size(
        "compute pipeline",
        16,
        &capabilities,
        &[(&metadata, ShaderStage::Compute)],
    )
    .unwrap_err();
    assert!(matches!(
        error,
        RhiError::LimitExceeded {
            name: "max_immediate_data_size",
            required: 16,
            supported: 8,
        }
    ));
}

#[test]
fn binary16_constants_preserve_special_and_finite_values() {
    assert_eq!(binary16_to_f64(0x3c00), 1.0);
    assert_eq!(binary16_to_f64(0xc000), -2.0);
    assert_eq!(binary16_to_f64(0x0001), 2.0_f64.powi(-24));
    assert_eq!(binary16_to_f64(0x0002), 2.0 * 2.0_f64.powi(-24));
    assert_eq!(binary16_to_f64(0x8002), -2.0 * 2.0_f64.powi(-24));
    assert_eq!(binary16_to_f64(0x7c00), f64::INFINITY);
    assert!(binary16_to_f64(0x7e00).is_nan());
}

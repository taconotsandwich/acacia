use std::collections::BTreeSet;

use acacia_rhi::{
    GraphicsCapabilities, PipelineConstant, PipelineConstantValue, RhiError, RhiResult,
    ShaderEntryPointId, ShaderStage, ShaderStages,
};

use crate::{shader_artifact::ShaderMetadata, shader_reflection::ShaderEntryInterface};

pub(crate) struct PreparedShaderStage {
    pub(crate) entry_point: String,
    pub(crate) interface: ShaderEntryInterface,
    constant_names: Vec<String>,
    constant_values: Vec<f64>,
}

impl PreparedShaderStage {
    pub(crate) fn constants(&self) -> Vec<(&str, f64)> {
        self.constant_names
            .iter()
            .zip(&self.constant_values)
            .map(|(name, value)| (name.as_str(), *value))
            .collect()
    }
}

#[cfg(test)]
pub(crate) fn test_shader_stage(interface: ShaderEntryInterface) -> PreparedShaderStage {
    PreparedShaderStage {
        entry_point: "test".into(),
        interface,
        constant_names: Vec::new(),
        constant_values: Vec::new(),
    }
}

pub(crate) fn prepare_shader_stage(
    object: &'static str,
    metadata: &ShaderMetadata,
    entry_point: ShaderEntryPointId,
    expected_stage: ShaderStage,
    constants: &[PipelineConstant],
) -> RhiResult<PreparedShaderStage> {
    let entry_index = metadata
        .abi
        .shader
        .entry_points
        .binary_search_by_key(&entry_point, |entry| entry.id)
        .map_err(|_| {
            invalid(
                object,
                format!(
                    "logical shader entry point ({}, {}) is absent from the artifact ABI",
                    entry_point.namespace(),
                    entry_point.local()
                ),
            )
        })?;
    let entry = &metadata.abi.shader.entry_points[entry_index];
    if entry.stage != expected_stage {
        return Err(invalid(
            object,
            format!(
                "logical shader entry point ({}, {}) is {:?}, not {expected_stage:?}",
                entry_point.namespace(),
                entry_point.local(),
                entry.stage
            ),
        ));
    }

    let mut seen = BTreeSet::new();
    let mut constant_names = Vec::with_capacity(constants.len());
    let mut constant_values = Vec::with_capacity(constants.len());
    for constant in constants {
        if !seen.insert(constant.id) {
            return Err(invalid(
                object,
                format!("pipeline constant ID {} is duplicated", constant.id),
            ));
        }
        let mapping_index = metadata
            .abi
            .overrides
            .binary_search_by_key(&constant.id, |mapping| mapping.logical_id)
            .map_err(|_| {
                invalid(
                    object,
                    format!(
                        "pipeline constant ID {} is absent from the artifact ABI",
                        constant.id
                    ),
                )
            })?;
        let expected_type = metadata.override_types[mapping_index];
        if constant.value.ty() != expected_type {
            return Err(invalid(
                object,
                format!(
                    "pipeline constant ID {} is {:?}, expected {expected_type:?}",
                    constant.id,
                    constant.value.ty()
                ),
            ));
        }
        constant_names.push(metadata.abi.overrides[mapping_index].emitted_name.clone());
        constant_values.push(constant_value(constant.value));
    }
    Ok(PreparedShaderStage {
        entry_point: entry.emitted_symbol.clone(),
        interface: metadata.entry_interfaces[entry_index].clone(),
        constant_names,
        constant_values,
    })
}

pub(crate) fn validate_immediate_size(
    object: &'static str,
    requested: u32,
    capabilities: &GraphicsCapabilities,
    stages: &[(&ShaderMetadata, ShaderStage)],
) -> RhiResult<u32> {
    if !requested.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT) {
        return Err(invalid(
            object,
            "immediate data size is not four-byte aligned",
        ));
    }
    let mut expected = 0;
    for (metadata, stage) in stages {
        if metadata
            .abi
            .immediate_stages
            .contains(shader_stage_bits(*stage))
        {
            let size = metadata.abi.immediate_data_size;
            if expected != 0 && expected != size {
                return Err(invalid(
                    object,
                    "selected shader stages require incompatible immediate-data sizes",
                ));
            }
            expected = size;
        }
    }
    if requested != expected {
        return Err(invalid(
            object,
            format!(
                "immediate data size is {requested}, but selected shader stages require {expected}"
            ),
        ));
    }
    if requested > capabilities.limits.max_immediate_data_size {
        return Err(RhiError::LimitExceeded {
            name: "max_immediate_data_size",
            required: u64::from(requested),
            supported: u64::from(capabilities.limits.max_immediate_data_size),
        });
    }
    Ok(requested)
}

const fn shader_stage_bits(stage: ShaderStage) -> ShaderStages {
    match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
    }
}

fn constant_value(value: PipelineConstantValue) -> f64 {
    match value {
        PipelineConstantValue::Bool(value) => f64::from(u8::from(value)),
        PipelineConstantValue::I32(value) => f64::from(value),
        PipelineConstantValue::U32(value) => f64::from(value),
        PipelineConstantValue::F16(bits) => binary16_to_f64(bits),
        PipelineConstantValue::F32(value) => f64::from(value),
    }
}

fn binary16_to_f64(bits: u16) -> f64 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = (bits >> 10) & 0x1f;
    let fraction = bits & 0x03ff;
    match (exponent, fraction) {
        (0, 0) => sign * 0.0,
        (0, fraction) => sign * f64::from(fraction) * 2.0_f64.powi(-24),
        (0x1f, 0) => sign * f64::INFINITY,
        (0x1f, _) => f64::NAN,
        (exponent, fraction) => {
            sign * (1.0 + f64::from(fraction) / 1_024.0) * 2.0_f64.powi(i32::from(exponent) - 15)
        }
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, PipelineConstantType,
        ShaderAbiCore, ShaderAbiEntry, ShaderEntryPointId,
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
        assert!(
            prepare_shader_stage("compute pipeline", &metadata, id, ShaderStage::Vertex, &[])
                .is_err()
        );
        assert!(prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[PipelineConstant {
                id: 8,
                value: PipelineConstantValue::U32(1),
            }]
        )
        .is_err());
        assert!(prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[PipelineConstant {
                id: 7,
                value: PipelineConstantValue::I32(1),
            }]
        )
        .is_err());
        let duplicate = PipelineConstant {
            id: 7,
            value: PipelineConstantValue::U32(1),
        };
        assert!(prepare_shader_stage(
            "compute pipeline",
            &metadata,
            id,
            ShaderStage::Compute,
            &[duplicate, duplicate]
        )
        .is_err());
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
        assert!(validate_immediate_size(
            "compute pipeline",
            0,
            &capabilities,
            &[(&metadata, ShaderStage::Compute)]
        )
        .is_err());
        assert_eq!(
            validate_immediate_size(
                "render pipeline",
                0,
                &capabilities,
                &[(&metadata, ShaderStage::Vertex)]
            )
            .unwrap(),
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
        assert_eq!(binary16_to_f64(0x7c00), f64::INFINITY);
        assert!(binary16_to_f64(0x7e00).is_nan());
    }
}

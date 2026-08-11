use std::collections::BTreeMap;

use acacia_rhi::{
    PipelineConstantType, RhiError, RhiResult, ShaderDescriptor, ShaderStage, ShaderStages,
};

use crate::{
    decode_wgpu_backend_abi,
    shader_reflection::{reflect_entry_interfaces, ShaderEntryInterface},
    WgpuBackendAbi,
};

#[derive(Clone)]
pub(crate) struct ShaderMetadata {
    pub(crate) abi: WgpuBackendAbi,
    pub(crate) override_types: Vec<PipelineConstantType>,
    pub(crate) entry_interfaces: Vec<ShaderEntryInterface>,
}

pub(crate) fn validate_shader_artifact(
    descriptor: &ShaderDescriptor,
    source: &str,
    capabilities: naga::valid::Capabilities,
) -> RhiResult<ShaderMetadata> {
    for (name, digest) in [
        ("package", descriptor.package_digest),
        ("artifact", descriptor.artifact_digest),
        ("interface", descriptor.interface_digest),
    ] {
        if digest == [0; 32] {
            return Err(rejected(format!("shader {name} digest is zero")));
        }
    }
    let abi = decode_wgpu_backend_abi(&descriptor.artifact.backend_abi)
        .map_err(|error| rejected(error.to_string()))?;
    if abi.shader.interface_digest != descriptor.interface_digest {
        return Err(rejected(
            "wgpu ABI interface digest does not match the shader descriptor",
        ));
    }

    let module = naga::front::wgsl::parse_str(source)
        .map_err(|error| rejected(format!("WGSL parsing failed: {error}")))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
        .validate(&module)
        .map_err(|error| rejected(format!("WGSL validation failed: {error}")))?;

    validate_entry_points(&abi, &module)?;
    let override_types = validate_overrides(&abi, &module)?;
    validate_immediate_data(&abi, &module, &info)?;
    let entry_interfaces = reflect_entry_interfaces(&abi, &module, &info)?;
    Ok(ShaderMetadata {
        abi,
        override_types,
        entry_interfaces,
    })
}

pub(crate) fn enabled_naga_capabilities(
    features: wgpu::Features,
    downlevel: wgpu::DownlevelFlags,
) -> naga::valid::Capabilities {
    use naga::valid::Capabilities as C;
    let mut capabilities = C::empty();
    capabilities.set(C::IMMEDIATES, features.contains(wgpu::Features::IMMEDIATES));
    capabilities.set(C::FLOAT64, features.contains(wgpu::Features::SHADER_F64));
    capabilities.set(
        C::SHADER_FLOAT16,
        features.contains(wgpu::Features::SHADER_F16),
    );
    capabilities.set(
        C::SHADER_FLOAT16_IN_FLOAT32,
        downlevel.contains(wgpu::DownlevelFlags::SHADER_F16_IN_F32),
    );
    capabilities.set(
        C::TEXTURE_AND_SAMPLER_BINDING_ARRAY,
        features.contains(wgpu::Features::TEXTURE_BINDING_ARRAY),
    );
    capabilities.set(
        C::BUFFER_BINDING_ARRAY,
        features.contains(wgpu::Features::BUFFER_BINDING_ARRAY),
    );
    capabilities.set(
        C::STORAGE_TEXTURE_BINDING_ARRAY,
        features.contains(wgpu::Features::TEXTURE_BINDING_ARRAY)
            && features.contains(wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY),
    );
    capabilities.set(
        C::STORAGE_BUFFER_BINDING_ARRAY,
        features.contains(wgpu::Features::BUFFER_BINDING_ARRAY)
            && features.contains(wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY),
    );
    capabilities.set(
        C::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        features.contains(
            wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
        ),
    );
    capabilities.set(
        C::BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        features.contains(wgpu::Features::UNIFORM_BUFFER_BINDING_ARRAYS),
    );
    capabilities.set(
        C::STORAGE_TEXTURE_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        features.contains(wgpu::Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING),
    );
    capabilities.set(
        C::STORAGE_BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        features.contains(
            wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
        ),
    );
    capabilities.set(
        C::STORAGE_TEXTURE_16BIT_NORM_FORMATS,
        features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM),
    );
    capabilities.set(C::MULTIVIEW, features.contains(wgpu::Features::MULTIVIEW));
    capabilities.set(
        C::EARLY_DEPTH_TEST,
        features.contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST),
    );
    capabilities.set(
        C::MULTISAMPLED_SHADING,
        downlevel.contains(wgpu::DownlevelFlags::MULTISAMPLED_SHADING),
    );
    capabilities.set(
        C::DUAL_SOURCE_BLENDING,
        features.contains(wgpu::Features::DUAL_SOURCE_BLENDING),
    );
    capabilities.set(
        C::CUBE_ARRAY_TEXTURES,
        downlevel.contains(wgpu::DownlevelFlags::CUBE_ARRAY_TEXTURES),
    );
    capabilities
}

fn validate_entry_points(abi: &WgpuBackendAbi, module: &naga::Module) -> RhiResult<()> {
    if abi.shader.entry_points.len() != module.entry_points.len() {
        return Err(rejected(format!(
            "wgpu ABI declares {} entry points, but WGSL contains {}",
            abi.shader.entry_points.len(),
            module.entry_points.len()
        )));
    }
    let module_entries: BTreeMap<_, _> = module
        .entry_points
        .iter()
        .map(|entry| (entry.name.as_str(), entry.stage))
        .collect();
    for entry in &abi.shader.entry_points {
        let Some(stage) = module_entries.get(entry.emitted_symbol.as_str()) else {
            return Err(rejected(format!(
                "wgpu ABI entry point '{}' is absent from WGSL",
                entry.emitted_symbol
            )));
        };
        if shader_stage(*stage)? != entry.stage {
            return Err(rejected(format!(
                "wgpu ABI stage for entry point '{}' does not match WGSL",
                entry.emitted_symbol
            )));
        }
    }
    Ok(())
}

fn validate_overrides(
    abi: &WgpuBackendAbi,
    module: &naga::Module,
) -> RhiResult<Vec<PipelineConstantType>> {
    if abi.overrides.len() != module.overrides.len() {
        return Err(rejected(format!(
            "wgpu ABI declares {} overrides, but WGSL contains {}",
            abi.overrides.len(),
            module.overrides.len()
        )));
    }
    let mut module_overrides = BTreeMap::new();
    for (_, value) in module.overrides.iter() {
        let name = value
            .name
            .as_deref()
            .ok_or_else(|| rejected("WGSL contains an unnamed override"))?;
        let ty = override_type(&module.types[value.ty].inner)
            .ok_or_else(|| rejected(format!("WGSL override '{name}' has an unsupported type")))?;
        if module_overrides.insert(name, ty).is_some() {
            return Err(rejected(format!(
                "WGSL contains duplicate override name '{name}'"
            )));
        }
    }

    abi.overrides
        .iter()
        .map(|mapping| {
            module_overrides
                .get(mapping.emitted_name.as_str())
                .copied()
                .ok_or_else(|| {
                    rejected(format!(
                        "wgpu ABI override '{}' is absent from WGSL",
                        mapping.emitted_name
                    ))
                })
        })
        .collect()
}

fn validate_immediate_data(
    abi: &WgpuBackendAbi,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> RhiResult<()> {
    let mut immediates = module
        .global_variables
        .iter()
        .filter(|(_, variable)| variable.space == naga::AddressSpace::Immediate);
    let immediate = immediates.next();
    if immediates.next().is_some() {
        return Err(rejected(
            "WGSL contains more than one immediate-data declaration",
        ));
    }

    let (size, stages) = match immediate {
        None => (0, ShaderStages::empty()),
        Some((handle, variable)) => {
            let mut layouter = naga::proc::Layouter::default();
            layouter
                .update(module.to_ctx())
                .map_err(|error| rejected(format!("WGSL layout failed: {error}")))?;
            let mut stages = ShaderStages::empty();
            for (index, entry) in module.entry_points.iter().enumerate() {
                if !info.get_entry_point(index)[handle].is_empty() {
                    stages |= shader_stage_bits(entry.stage)?;
                }
            }
            let size = align_immediate_size(layouter[variable.ty].size)?;
            (size, stages)
        }
    };
    if size != abi.immediate_data_size || stages != abi.immediate_stages {
        return Err(rejected(format!(
            "wgpu ABI immediate data ({size} bytes, stages {stages:?}) does not match WGSL"
        )));
    }
    Ok(())
}

fn align_immediate_size(size: u32) -> RhiResult<u32> {
    let alignment = acacia_rhi::IMMEDIATE_DATA_ALIGNMENT;
    size.checked_add(alignment - 1)
        .map(|value| value / alignment * alignment)
        .ok_or_else(|| rejected("WGSL immediate-data size overflows u32"))
}

fn override_type(value: &naga::TypeInner) -> Option<PipelineConstantType> {
    let naga::TypeInner::Scalar(scalar) = value else {
        return None;
    };
    match (scalar.kind, scalar.width) {
        (naga::ScalarKind::Bool, _) => Some(PipelineConstantType::Bool),
        (naga::ScalarKind::Sint, 4) => Some(PipelineConstantType::I32),
        (naga::ScalarKind::Uint, 4) => Some(PipelineConstantType::U32),
        (naga::ScalarKind::Float, 2) => Some(PipelineConstantType::F16),
        (naga::ScalarKind::Float, 4) => Some(PipelineConstantType::F32),
        _ => None,
    }
}

fn shader_stage(value: naga::ShaderStage) -> RhiResult<ShaderStage> {
    match value {
        naga::ShaderStage::Vertex => Ok(ShaderStage::Vertex),
        naga::ShaderStage::Fragment => Ok(ShaderStage::Fragment),
        naga::ShaderStage::Compute => Ok(ShaderStage::Compute),
        _ => Err(rejected("WGSL contains a stage unsupported by acacia-rhi")),
    }
}

fn shader_stage_bits(value: naga::ShaderStage) -> RhiResult<ShaderStages> {
    Ok(match shader_stage(value)? {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
    })
}

fn rejected(reason: impl Into<String>) -> RhiError {
    RhiError::ShaderRejected {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        ArtifactFormatId, BackendId, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact,
        ShaderEntryPointId, ShaderStage,
    };

    use super::*;
    use crate::{encode_wgpu_backend_abi, WgpuOverrideMap};

    const SOURCE: &str = r#"
override emitted_scale: f32 = 1.0;
@group(0) @binding(4) var<uniform> emitted_input: vec4<f32>;

@vertex
fn emitted_vertex() -> @builtin(position) vec4<f32> {
    return vec4<f32>(emitted_scale + emitted_input.x, 0.0, 0.0, 1.0);
}
"#;

    const IMMEDIATE_SOURCE: &str = r#"
struct ImmediateData {
    position: vec4<f32>,
}

var<immediate> immediate_data: ImmediateData;

@vertex
fn emitted_vertex() -> @builtin(position) vec4<f32> {
    return immediate_data.position;
}
"#;

    fn fixture_descriptor() -> ShaderDescriptor {
        let interface_digest = [9; 32];
        let abi = WgpuBackendAbi {
            shader: ShaderAbiCore {
                interface_digest,
                entry_points: vec![ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 1).unwrap(),
                    stage: ShaderStage::Vertex,
                    emitted_symbol: "emitted_vertex".to_string(),
                    extension: (),
                }],
            },
            overrides: vec![WgpuOverrideMap {
                logical_id: 12,
                emitted_name: "emitted_scale".to_string(),
            }],
            immediate_data_size: 0,
            immediate_stages: ShaderStages::empty(),
        };
        ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: SOURCE.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }
    }

    fn validate(descriptor: &ShaderDescriptor, source: &str) -> RhiResult<ShaderMetadata> {
        validate_shader_artifact(descriptor, source, naga::valid::Capabilities::all())
    }

    #[test]
    fn validates_exact_wgsl_abi() {
        let descriptor = fixture_descriptor();
        let metadata = validate(&descriptor, SOURCE).unwrap();
        assert_eq!(metadata.override_types, [PipelineConstantType::F32]);
        assert_eq!(
            metadata.entry_interfaces[0].bindings[0].key,
            crate::shader_reflection::ShaderBindingKey {
                group: 0,
                binding: 4,
            }
        );
    }

    #[test]
    fn validates_reflected_immediate_size_and_stage_use() {
        let mut descriptor = fixture_descriptor();
        let mut abi = decode_wgpu_backend_abi(&descriptor.artifact.backend_abi).unwrap();
        abi.overrides.clear();
        abi.immediate_data_size = 16;
        abi.immediate_stages = ShaderStages::VERTEX;
        descriptor.artifact.payload = IMMEDIATE_SOURCE.as_bytes().into();
        descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
        assert!(validate(&descriptor, IMMEDIATE_SOURCE).is_ok());

        abi.immediate_data_size = 32;
        descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
        assert!(validate(&descriptor, IMMEDIATE_SOURCE).is_err());
    }

    #[test]
    fn rejects_interface_and_entry_mismatches() {
        let mut descriptor = fixture_descriptor();
        descriptor.interface_digest = [8; 32];
        assert!(validate(&descriptor, SOURCE).is_err());

        let mut descriptor = fixture_descriptor();
        descriptor.artifact.payload = SOURCE
            .replace("emitted_vertex", "renamed")
            .into_bytes()
            .into();
        let source = std::str::from_utf8(&descriptor.artifact.payload).unwrap();
        assert!(validate(&descriptor, source).is_err());
    }

    #[test]
    fn rejects_override_stage_and_immediate_mismatches() {
        let mut descriptor = fixture_descriptor();
        descriptor.artifact.payload = SOURCE
            .replace("emitted_scale", "renamed_scale")
            .into_bytes()
            .into();
        let source = std::str::from_utf8(&descriptor.artifact.payload).unwrap();
        assert!(validate(&descriptor, source).is_err());

        let mut descriptor = fixture_descriptor();
        let mut abi = decode_wgpu_backend_abi(&descriptor.artifact.backend_abi).unwrap();
        abi.shader.entry_points[0].stage = ShaderStage::Fragment;
        descriptor.artifact.backend_abi = encode_wgpu_backend_abi(&abi).unwrap().into();
        assert!(validate(&descriptor, SOURCE).is_err());
    }

    #[test]
    fn rejects_zero_identity_digests() {
        for field in 0..3 {
            let mut descriptor = fixture_descriptor();
            match field {
                0 => descriptor.package_digest = [0; 32],
                1 => descriptor.artifact_digest = [0; 32],
                _ => descriptor.interface_digest = [0; 32],
            }
            assert!(validate(&descriptor, SOURCE).is_err());
        }
    }
}

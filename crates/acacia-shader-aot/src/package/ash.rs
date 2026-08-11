use std::sync::Arc;

use acacia_rhi::{ShaderAbi, ShaderAbiEntry};
use acacia_rhi_ash::{
    encode_ash_backend_abi, AshBackendAbi, VulkanBindingMap, VulkanBufferBindingRequirement,
    VulkanEntryPointExtension, VulkanSizedBinding, VulkanTarget,
};

use crate::emit::backends::emit_spirv;

use super::metadata::PreparedVariant;

const SPIRV_MAGIC: [u8; 4] = 0x0723_0203_u32.to_le_bytes();

pub(super) struct AshVariantArtifact {
    pub payload: Arc<[u8]>,
    pub backend_abi: Arc<[u8]>,
}

pub(super) fn compile_ash_variant(variant: &PreparedVariant) -> Result<AshVariantArtifact, String> {
    // Like a metallib, this module is fully compiled ahead of time, so pipeline
    // creation has nowhere to specialize an unresolved override; none are baked.
    if !variant.overrides.is_empty() {
        return Err(
            "direct Vulkan packages require every pipeline override to be expanded into a build-time shader variant"
                .to_string(),
        );
    }

    // Metal prefixes symbols because variants share one linked namespace. Each
    // SPIR-V module is isolated, and its variant entry list is already unique.
    let (payload, emitted_entries) = emit_spirv(&variant.module, &variant.info)?;
    if !payload.len().is_multiple_of(4) || !payload.starts_with(&SPIRV_MAGIC) {
        return Err(format!(
            "SPIR-V emission for '{}' produced an invalid module",
            variant.key.shader
        ));
    }
    if emitted_entries.len() != variant.entries.len() {
        return Err(format!(
            "SPIR-V emission for '{}' changed the entry point count",
            variant.key.shader
        ));
    }

    let mut entry_points = Vec::with_capacity(variant.entries.len());
    for (index, logical) in variant.entries.iter().enumerate() {
        let emitted = &emitted_entries[index];
        let metadata = &variant.entry_metadata[index];
        // The emitter's default binding map resolves to identity today. Encoding
        // the resolved pair makes a future remap decoded data, not a backend assumption.
        let mut bindings = metadata
            .used_bindings
            .iter()
            .map(|binding| VulkanBindingMap {
                group: binding.group,
                binding: binding.binding,
                descriptor_set: binding.group,
                descriptor_binding: binding.binding,
            })
            .collect::<Vec<_>>();
        bindings.sort_by_key(|binding| (binding.group, binding.binding));
        let mut sized_bindings = metadata
            .sized_bindings
            .iter()
            .map(|binding| VulkanSizedBinding {
                group: binding.group,
                binding: binding.binding,
            })
            .collect::<Vec<_>>();
        sized_bindings.sort_by_key(|binding| (binding.group, binding.binding));
        let mut buffer_binding_requirements = metadata
            .buffer_binding_requirements
            .iter()
            .map(|requirement| VulkanBufferBindingRequirement {
                group: requirement.binding.group,
                binding: requirement.binding.binding,
                minimum_size: requirement.minimum_size,
            })
            .collect::<Vec<_>>();
        buffer_binding_requirements
            .sort_by_key(|requirement| (requirement.group, requirement.binding));
        entry_points.push(ShaderAbiEntry {
            id: logical.id,
            stage: logical.stage,
            emitted_symbol: emitted.emitted_name.clone(),
            extension: VulkanEntryPointExtension {
                workgroup_size: metadata.workgroup_size,
                workgroup_memory_size: metadata.workgroup_memory_size,
                push_constant_size: metadata
                    .uses_immediate
                    .then_some(variant.immediate_data_size),
                bindings,
                sized_bindings,
                buffer_binding_requirements,
                baked_constants: Vec::new(),
            },
        });
    }
    entry_points.sort_by_key(|entry| entry.id);

    // Keep SPIR-V 1.3 synchronized with emit_spirv's lang_version; it is the
    // Vulkan 1.1 baseline carried by this artifact.
    let abi = AshBackendAbi {
        target: VulkanTarget {
            api_version: [1, 1, 0],
            spirv_version: [1, 3],
        },
        shader: ShaderAbi {
            interface_digest: variant.interface_digest,
            entry_points,
        },
    };
    let backend_abi = encode_ash_backend_abi(&abi)
        .map_err(|error| format!("failed to encode Vulkan backend ABI: {error}"))?;
    Ok(AshVariantArtifact {
        payload: payload.into(),
        backend_abi: backend_abi.into(),
    })
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{ArtifactFormatId, BackendId, ShaderStage};
    use acacia_shader::{ShaderLibrary, ShaderVariantSet};

    use crate::{build_shader_library, ShaderBackend};

    use super::SPIRV_MAGIC;

    const SOURCE: &str = r#"@group(2) @binding(3)
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(8, 2, 1)
fn compute_main() {
    values[0] = values[0] + 1u;
}

@vertex
fn vertex_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fragment_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;
    const SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "ash_fixture",
        root_path: "ash_fixture.wgsl",
        root_source: SOURCE,
        includes: &[],
        define_sets: &[&[]],
    }];

    const OVERRIDE_SOURCE: &str = r#"override emitted_scale: f32 = 1.0;

@vertex
fn vertex_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(emitted_scale, 0.0, 0.0, 1.0);
}
"#;
    const OVERRIDE_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "ash_override_fixture",
        root_path: "ash_override_fixture.wgsl",
        root_source: OVERRIDE_SOURCE,
        includes: &[],
        define_sets: &[&[]],
    }];

    #[test]
    fn ash_library_contains_spirv_and_decodable_metadata() {
        let library = build_shader_library(&[("fixture", SETS)], &[ShaderBackend::Ash]).unwrap();
        let package = library.iter().next().unwrap().1;
        let ash = package.artifact(BackendId::VULKAN).unwrap();
        assert_eq!(ash.artifact.format, ArtifactFormatId::SPIR_V);
        assert!(package.artifact(BackendId::WGPU).is_none());
        assert!(ash.artifact.payload.starts_with(&SPIRV_MAGIC));

        let abi = acacia_rhi_ash::decode_ash_backend_abi(&ash.artifact.backend_abi).unwrap();
        assert_eq!(abi.shader.interface_digest, ash.interface_digest);
        assert_eq!(abi.shader.entry_points.len(), package.entries().len());
        let compute = abi
            .shader
            .entry_points
            .iter()
            .find(|entry| entry.stage == ShaderStage::Compute)
            .unwrap();
        assert_eq!(compute.extension.workgroup_size, Some([8, 2, 1]));
        assert_eq!(compute.extension.bindings.len(), 1);
        let binding = compute.extension.bindings[0];
        assert_eq!(binding.descriptor_set, binding.group);
        assert_eq!(binding.descriptor_binding, binding.binding);

        for stage in [ShaderStage::Vertex, ShaderStage::Fragment] {
            let entry = abi
                .shader
                .entry_points
                .iter()
                .find(|entry| entry.stage == stage)
                .unwrap();
            assert_eq!(entry.extension.workgroup_size, None);
            assert_eq!(entry.extension.workgroup_memory_size, 0);
        }
    }

    #[test]
    fn wgpu_and_ash_artifacts_survive_library_round_trip() {
        let library = build_shader_library(
            &[("fixture", SETS)],
            &[ShaderBackend::Wgpu, ShaderBackend::Ash],
        )
        .unwrap();
        let package = library.iter().next().unwrap().1;
        assert_eq!(package.artifacts().len(), 2);
        assert!(package.artifact(BackendId::WGPU).is_some());
        assert!(package.artifact(BackendId::VULKAN).is_some());

        let encoded = library.encode().unwrap();
        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        let package = decoded.iter().next().unwrap().1;
        assert_eq!(package.artifacts().len(), 2);
        assert!(package.artifact(BackendId::WGPU).is_some());
        assert!(package.artifact(BackendId::VULKAN).is_some());
    }

    #[test]
    fn ash_rejects_unexpanded_pipeline_overrides() {
        let error = build_shader_library(&[("fixture", OVERRIDE_SETS)], &[ShaderBackend::Ash])
            .err()
            .expect("Ash must reject unresolved overrides");
        assert!(error.to_string().contains("override"));
    }
}

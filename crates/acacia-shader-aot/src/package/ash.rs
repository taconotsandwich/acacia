use std::sync::Arc;

use acacia_rhi::{ShaderAbi, ShaderAbiEntry};
use acacia_rhi_ash::{
    AshBackendAbi, VulkanBindingMap, VulkanBufferBindingRequirement, VulkanEntryPointExtension,
    VulkanSizedBinding, VulkanTarget, encode_ash_backend_abi,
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
    let emitted = emit_spirv(&variant.module, &variant.info)?;
    let payload = emitted.bytes;
    let emitted_entries = emitted.entry_points;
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
    let mut abi = AshBackendAbi {
        reflection: Default::default(),
        target: VulkanTarget {
            api_version: [1, 1, 0],
            spirv_version: [1, 3],
        },
        shader: ShaderAbi {
            interface_digest: variant.interface_digest,
            entry_points,
        },
    };
    acacia_rhi_ash::bake_ash_shader_reflection(&mut abi, &payload, &emitted.reflection_module)
        .map_err(|error| format!("failed to bake Vulkan reflection: {error}"))?;
    let backend_abi = encode_ash_backend_abi(&abi)
        .map_err(|error| format!("failed to encode Vulkan backend ABI: {error}"))?;
    Ok(AshVariantArtifact {
        payload: payload.into(),
        backend_abi: backend_abi.into(),
    })
}

#[cfg(test)]
#[path = "../tests/package/ash/mod.rs"]
mod tests;

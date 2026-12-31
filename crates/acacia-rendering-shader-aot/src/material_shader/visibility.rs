use std::collections::HashMap;

use acacia_render::material::MaterialPass;
use acacia_rhi::{ShaderStage, ShaderStages};
use acacia_shader_aot::PreparedVariant;

use super::MaterialShaderCompileError;

pub(super) fn binding_visibility(
    visibility: &HashMap<u32, ShaderStages>,
    binding: u32,
    label: &str,
) -> Result<ShaderStages, MaterialShaderCompileError> {
    visibility
        .get(&binding)
        .copied()
        .filter(|stages| !stages.is_empty())
        .ok_or_else(|| MaterialShaderCompileError::UnusedMaterialResource {
            label: label.to_owned(),
        })
}

pub(super) fn material_binding_visibilities(
    prepared: &PreparedVariant,
    passes: &[MaterialPass],
    material_group: u32,
) -> HashMap<u32, ShaderStages> {
    let mut visibility = HashMap::new();
    for pass in passes {
        add_entry_binding_visibility(
            prepared,
            &pass.vertex_entry,
            ShaderStage::Vertex,
            ShaderStages::VERTEX,
            material_group,
            &mut visibility,
        );
        if let Some(fragment) = &pass.fragment_entry {
            add_entry_binding_visibility(
                prepared,
                fragment,
                ShaderStage::Fragment,
                ShaderStages::FRAGMENT,
                material_group,
                &mut visibility,
            );
        }
    }
    visibility
}

fn add_entry_binding_visibility(
    prepared: &PreparedVariant,
    name: &str,
    stage: ShaderStage,
    stage_bits: ShaderStages,
    material_group: u32,
    visibility: &mut HashMap<u32, ShaderStages>,
) {
    let Some(index) = prepared
        .entries
        .iter()
        .position(|entry| entry.name == name && entry.stage == stage)
    else {
        return;
    };
    for binding in &prepared.entry_metadata[index].used_bindings {
        if binding.group == material_group {
            visibility
                .entry(binding.binding)
                .and_modify(|current| *current |= stage_bits)
                .or_insert(stage_bits);
        }
    }
}

pub(super) fn surface_binding_visibilities(
    prepared: &PreparedVariant,
    material_group: u32,
) -> HashMap<u32, ShaderStages> {
    let mut visibility = HashMap::new();
    for entry in &prepared.entries {
        let bits = match entry.stage {
            ShaderStage::Vertex => ShaderStages::VERTEX,
            ShaderStage::Fragment => ShaderStages::FRAGMENT,
            ShaderStage::Compute => continue,
        };
        add_entry_binding_visibility(
            prepared,
            &entry.name,
            entry.stage,
            bits,
            material_group,
            &mut visibility,
        );
    }
    visibility
}

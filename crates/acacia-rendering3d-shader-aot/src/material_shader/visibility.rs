use std::collections::HashMap;

use acacia_material::MaterialPass;
use acacia_rhi::{ShaderStage, ShaderStages};

use acacia_shader_aot::PreparedVariant;

use super::MATERIAL_GROUP;

pub(super) fn binding_visibility(
    visibility: &HashMap<u32, ShaderStages>,
    binding: u32,
    label: &str,
) -> Result<ShaderStages, String> {
    visibility
        .get(&binding)
        .copied()
        .filter(|stages| !stages.is_empty())
        .ok_or_else(|| format!("{label} is not used by any declared material pass"))
}

pub(super) fn material_binding_visibilities(
    prepared: &PreparedVariant,
    passes: &[MaterialPass],
) -> HashMap<u32, ShaderStages> {
    let mut visibility = HashMap::new();
    for pass in passes {
        add_entry_binding_visibility(
            prepared,
            &pass.vertex_entry,
            ShaderStage::Vertex,
            ShaderStages::VERTEX,
            &mut visibility,
        );
        if let Some(fragment) = &pass.fragment_entry {
            add_entry_binding_visibility(
                prepared,
                fragment,
                ShaderStage::Fragment,
                ShaderStages::FRAGMENT,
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
        if binding.group == MATERIAL_GROUP {
            visibility
                .entry(binding.binding)
                .and_modify(|current| *current |= stage_bits)
                .or_insert(stage_bits);
        }
    }
}

use std::collections::{HashMap, HashSet};

use acacia_material::{MaterialBlendMode, MaterialPass, MaterialPassDescriptor, MaterialPassPhase};
use acacia_rhi::ShaderStage;

use acacia_shader_aot::PreparedVariant;

pub(super) fn compile_passes(
    descriptors: &[MaterialPassDescriptor],
    prepared: &PreparedVariant,
) -> Result<Vec<MaterialPass>, String> {
    if descriptors.is_empty() {
        return Err("material shader must declare at least one pass".to_string());
    }
    let entries = prepared
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.stage))
        .collect::<HashMap<_, _>>();
    let mut names = HashSet::new();
    let mut compiled = Vec::with_capacity(descriptors.len());
    for pass in descriptors {
        super::validate_name("material pass", &pass.name)?;
        if !names.insert(pass.name.as_str()) {
            return Err(format!(
                "material pass '{}' is declared more than once",
                pass.name
            ));
        }
        require_entry(&entries, &pass.vertex_entry, ShaderStage::Vertex)?;
        if let Some(fragment) = &pass.fragment_entry {
            require_entry(&entries, fragment, ShaderStage::Fragment)?;
        } else if matches!(
            pass.phase,
            MaterialPassPhase::Opaque | MaterialPassPhase::Transparent
        ) {
            return Err(format!(
                "{:?} material pass '{}' requires a fragment entry point",
                pass.phase, pass.name
            ));
        }
        validate_pass_blend(pass)?;
        compiled.push(MaterialPass {
            name: pass.name.clone(),
            phase: pass.phase,
            vertex_entry: pass.vertex_entry.clone(),
            fragment_entry: pass.fragment_entry.clone(),
            cull: pass.cull,
            front_face: pass.front_face,
            depth_compare: pass.depth_compare,
            depth_write: pass
                .depth_write
                .unwrap_or_else(|| pass.phase.default_depth_write()),
            blend: pass.blend,
        });
    }
    Ok(compiled)
}

fn require_entry(
    entries: &HashMap<&str, ShaderStage>,
    name: &str,
    expected: ShaderStage,
) -> Result<(), String> {
    match entries.get(name) {
        Some(stage) if *stage == expected => Ok(()),
        Some(stage) => Err(format!(
            "entry point '{name}' has stage {stage:?}, expected {expected:?}"
        )),
        None => Err(format!("shader has no entry point named '{name}'")),
    }
}

fn validate_pass_blend(pass: &MaterialPassDescriptor) -> Result<(), String> {
    match pass.phase {
        MaterialPassPhase::Transparent if pass.blend == MaterialBlendMode::Opaque => Err(format!(
            "transparent material pass '{}' must select a blend mode",
            pass.name
        )),
        MaterialPassPhase::Opaque | MaterialPassPhase::Shadow | MaterialPassPhase::DepthOnly
            if pass.blend != MaterialBlendMode::Opaque =>
        {
            Err(format!(
                "{:?} material pass '{}' cannot enable color blending",
                pass.phase, pass.name
            ))
        }
        _ => Ok(()),
    }
}

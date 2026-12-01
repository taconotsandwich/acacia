use std::collections::{HashMap, HashSet};

use acacia_render::material::{MaterialBlendMode, MaterialPass, MaterialPassDescriptor, MaterialPassPhase};
use acacia_rhi::ShaderStage;
use acacia_shader_aot::PreparedVariant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MaterialShaderDomain {
    Scene3D,
    Ui,
}

impl MaterialShaderDomain {
    pub(super) fn material_group(self) -> u32 {
        match self {
            Self::Scene3D => 3,
            Self::Ui => 1,
        }
    }
}

pub(super) fn compile_passes(
    descriptors: &[MaterialPassDescriptor],
    prepared: &PreparedVariant,
) -> Result<(MaterialShaderDomain, Vec<MaterialPass>), String> {
    if descriptors.is_empty() {
        return Err("material shader must declare at least one pass".to_string());
    }
    let has_ui = descriptors.iter().any(|pass| pass.phase == MaterialPassPhase::Ui);
    let has_3d = descriptors.iter().any(|pass| pass.phase != MaterialPassPhase::Ui);
    if has_ui && has_3d {
        return Err("material shader cannot mix ui passes with 3D render passes".to_string());
    }
    let domain = if has_ui {
        MaterialShaderDomain::Ui
    } else {
        MaterialShaderDomain::Scene3D
    };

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
            return Err(format!("material pass '{}' is declared more than once", pass.name));
        }
        require_entry(&entries, &pass.vertex_entry, ShaderStage::Vertex)?;
        if let Some(fragment) = &pass.fragment_entry {
            require_entry(&entries, fragment, ShaderStage::Fragment)?;
        } else if matches!(
            pass.phase,
            MaterialPassPhase::Opaque | MaterialPassPhase::Transparent | MaterialPassPhase::Ui
        ) {
            return Err(format!(
                "{:?} material pass '{}' requires a fragment entry point",
                pass.phase, pass.name
            ));
        }
        if pass.phase == MaterialPassPhase::Ui && pass.depth_write == Some(true) {
            return Err(format!("ui material pass '{}' cannot enable depth writes", pass.name));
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
            depth_write: pass.depth_write.unwrap_or_else(|| pass.phase.default_depth_write()),
            blend: pass.blend,
        });
    }
    Ok((domain, compiled))
}

fn require_entry(entries: &HashMap<&str, ShaderStage>, name: &str, expected: ShaderStage) -> Result<(), String> {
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
        MaterialPassPhase::Transparent
        | MaterialPassPhase::Ui
        | MaterialPassPhase::Opaque
        | MaterialPassPhase::Shadow
        | MaterialPassPhase::DepthOnly => Ok(()),
    }
}

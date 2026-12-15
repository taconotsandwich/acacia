use std::collections::{HashMap, HashSet};

use acacia_render::material::{MaterialBlendMode, MaterialPass, MaterialPassDescriptor, MaterialPassPhase};
use acacia_rhi::ShaderStage;
use acacia_shader_aot::PreparedVariant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MaterialShaderDomain {
    Scene3D,
    UI,
}

impl MaterialShaderDomain {
    pub(super) fn material_group(self) -> u32 {
        match self {
            Self::Scene3D => 3,
            Self::UI => 1,
        }
    }
}

use super::MaterialShaderCompileError;

pub(super) fn compile_passes(
    descriptors: &[MaterialPassDescriptor],
    prepared: &PreparedVariant,
) -> Result<(MaterialShaderDomain, Vec<MaterialPass>), MaterialShaderCompileError> {
    if descriptors.is_empty() {
        return Err(MaterialShaderCompileError::NoPasses);
    }
    let has_ui = descriptors.iter().any(|pass| pass.phase == MaterialPassPhase::UI);
    let has_3d = descriptors.iter().any(|pass| pass.phase != MaterialPassPhase::UI);
    if has_ui && has_3d {
        return Err(MaterialShaderCompileError::MixedUIAnd3DPasses);
    }
    let domain = if has_ui {
        MaterialShaderDomain::UI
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
            return Err(MaterialShaderCompileError::DuplicatePass {
                name: pass.name.clone(),
            });
        }
        require_entry(&entries, &pass.vertex_entry, ShaderStage::Vertex)?;
        if let Some(fragment) = &pass.fragment_entry {
            require_entry(&entries, fragment, ShaderStage::Fragment)?;
        } else if matches!(
            pass.phase,
            MaterialPassPhase::Opaque | MaterialPassPhase::Transparent | MaterialPassPhase::UI
        ) {
            return Err(MaterialShaderCompileError::PassRequiresFragmentEntry {
                phase: pass.phase,
                name: pass.name.clone(),
            });
        }
        if pass.phase == MaterialPassPhase::UI && pass.depth_write == Some(true) {
            return Err(MaterialShaderCompileError::UIPassDepthWriteUnsupported {
                name: pass.name.clone(),
            });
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

fn require_entry(
    entries: &HashMap<&str, ShaderStage>,
    name: &str,
    expected: ShaderStage,
) -> Result<(), MaterialShaderCompileError> {
    match entries.get(name) {
        Some(stage) if *stage == expected => Ok(()),
        Some(stage) => Err(MaterialShaderCompileError::WrongEntryPointStage {
            name: name.to_owned(),
            actual: *stage,
            expected,
        }),
        None => Err(MaterialShaderCompileError::MissingEntryPoint { name: name.to_owned() }),
    }
}

fn validate_pass_blend(pass: &MaterialPassDescriptor) -> Result<(), MaterialShaderCompileError> {
    match pass.phase {
        MaterialPassPhase::Transparent if pass.blend == MaterialBlendMode::Opaque => {
            Err(MaterialShaderCompileError::TransparentPassNeedsBlend {
                name: pass.name.clone(),
            })
        }
        MaterialPassPhase::Opaque | MaterialPassPhase::Shadow | MaterialPassPhase::DepthOnly
            if pass.blend != MaterialBlendMode::Opaque =>
        {
            Err(MaterialShaderCompileError::PassCannotBlend {
                phase: pass.phase,
                name: pass.name.clone(),
            })
        }
        MaterialPassPhase::Transparent
        | MaterialPassPhase::UI
        | MaterialPassPhase::Opaque
        | MaterialPassPhase::Shadow
        | MaterialPassPhase::DepthOnly => Ok(()),
    }
}

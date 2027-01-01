use std::collections::{HashMap, HashSet};

use acacia_render::material::{MaterialBlendMode, MaterialPass, MaterialPassDescriptor, MaterialPassTag};
use acacia_rhi::ShaderStage;
use acacia_shader_aot::PreparedVariant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaterialShaderDomain {
    Scene3D,
    UI,
    Sprite2D,
}

impl MaterialShaderDomain {
    /// What `passes` draw. They all draw the same.
    pub(crate) fn of(passes: &[MaterialPassDescriptor]) -> Result<Self, MaterialShaderCompileError> {
        let has = |tag: &MaterialPassTag| passes.iter().any(|pass| pass.tag == *tag);
        let has_ui = has(&MaterialPassTag::UI);
        let has_sprite = has(&MaterialPassTag::SPRITE);
        let has_3d = passes
            .iter()
            .any(|pass| pass.tag != MaterialPassTag::UI && pass.tag != MaterialPassTag::SPRITE);
        match (has_ui, has_sprite, has_3d) {
            (false, false, false) => Err(MaterialShaderCompileError::NoPasses),
            (true, false, true) => Err(MaterialShaderCompileError::MixedUIAnd3DPasses),
            (true, true, _) | (_, true, true) => Err(MaterialShaderCompileError::MixedSpritePasses),
            (true, false, false) => Ok(Self::UI),
            (false, true, false) => Ok(Self::Sprite2D),
            (false, false, true) => Ok(Self::Scene3D),
        }
    }

    pub(crate) fn material_group(self) -> u32 {
        match self {
            Self::Scene3D => 3,
            Self::UI => 1,
            Self::Sprite2D => 2,
        }
    }
}

use super::MaterialShaderCompileError;

pub(super) fn compile_passes(
    descriptors: &[MaterialPassDescriptor],
    prepared: &PreparedVariant,
) -> Result<Vec<MaterialPass>, MaterialShaderCompileError> {
    let entries = prepared
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.stage))
        .collect::<HashMap<_, _>>();
    let mut names = HashSet::new();
    let mut compiled = Vec::with_capacity(descriptors.len());
    for pass in descriptors {
        super::validate_name("material pass", &pass.name)?;
        super::validate_name("material pass tag", pass.tag.name())?;
        if !names.insert(pass.name.as_str()) {
            return Err(MaterialShaderCompileError::DuplicatePass {
                name: pass.name.clone(),
            });
        }
        require_entry(&entries, &pass.vertex_entry, ShaderStage::Vertex)?;
        if let Some(fragment) = &pass.fragment_entry {
            require_entry(&entries, fragment, ShaderStage::Fragment)?;
        } else if [
            MaterialPassTag::OPAQUE,
            MaterialPassTag::TRANSPARENT,
            MaterialPassTag::UI,
            MaterialPassTag::SPRITE,
        ]
        .contains(&pass.tag)
        {
            return Err(MaterialShaderCompileError::PassRequiresFragmentEntry {
                tag: pass.tag.clone(),
                name: pass.name.clone(),
            });
        }
        if pass.tag == MaterialPassTag::UI && pass.depth_write == Some(true) {
            return Err(MaterialShaderCompileError::UIPassDepthWriteUnsupported {
                name: pass.name.clone(),
            });
        }
        if pass.tag == MaterialPassTag::SPRITE && pass.depth_write == Some(true) {
            return Err(MaterialShaderCompileError::SpritePassDepthWriteUnsupported {
                name: pass.name.clone(),
            });
        }
        validate_pass_blend(pass)?;
        compiled.push(MaterialPass {
            name: pass.name.clone(),
            tag: pass.tag.clone(),
            vertex_entry: pass.vertex_entry.clone(),
            fragment_entry: pass.fragment_entry.clone(),
            cull: pass.cull,
            front_face: pass.front_face,
            depth_compare: pass.depth_compare,
            depth_write: pass.depth_write.unwrap_or_else(|| pass.tag.default_depth_write()),
            blend: pass.blend,
        });
    }
    Ok(compiled)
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

/// Transparent passes must blend, and opaque, shadow and depth-only passes
/// must not. UI passes and every other tag may do either.
fn validate_pass_blend(pass: &MaterialPassDescriptor) -> Result<(), MaterialShaderCompileError> {
    if pass.tag == MaterialPassTag::TRANSPARENT && pass.blend == MaterialBlendMode::Opaque {
        return Err(MaterialShaderCompileError::TransparentPassNeedsBlend {
            name: pass.name.clone(),
        });
    }
    let never_blends = [
        MaterialPassTag::OPAQUE,
        MaterialPassTag::SHADOW,
        MaterialPassTag::DEPTH_ONLY,
    ];
    if never_blends.contains(&pass.tag) && pass.blend != MaterialBlendMode::Opaque {
        return Err(MaterialShaderCompileError::PassCannotBlend {
            tag: pass.tag.clone(),
            name: pass.name.clone(),
        });
    }
    Ok(())
}

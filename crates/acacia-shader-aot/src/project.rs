//! Pack-time validation of project-side shader content: `.wgsl` assets and
//! the effect-derived vfx `particle_sim` define sets.

use std::collections::{BTreeMap, BTreeSet};

use acacia_shader::{
    content_key, preprocess, validate_composed_wgsl, ComposedVariant, InMemorySourceProvider,
    ShaderError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectShaderSource {
    pub library_key: String,
    pub virtual_path: String,
    pub source: String,
}

pub fn compose_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<ComposedVariant, String> {
    let mut provider = InMemorySourceProvider::new();
    for (path, text) in imports {
        provider.insert(path.clone(), text.clone());
    }
    let defines = BTreeSet::new();
    let output =
        preprocess(&shader.virtual_path, &shader.source, &defines, &provider).map_err(|error| {
            match error {
                ShaderError::ImportNotFound { path } => format!(
                    "shader '{}': #import \"{path}\" does not name a project .wgsl asset",
                    shader.virtual_path
                ),
                other => format!("shader '{}': {other}", shader.virtual_path),
            }
        })?;
    validate_composed_wgsl(&output.wgsl).map_err(|diagnostic| {
        format!(
            "shader '{}':\n{}",
            shader.virtual_path,
            output.source_map.rewrite_error(&diagnostic)
        )
    })?;
    Ok(ComposedVariant {
        set_name: shader.library_key.clone(),
        content_key: content_key(&output.wgsl, &defines),
        defines,
        wgsl: output.wgsl,
    })
}

/// Validate one project `.wgsl` asset as it will be packed.
///
/// `virtual_path` is the asset's canonical project-relative path (it names
/// the file in diagnostics and anchors relative `#import` resolution).
/// `imports` maps the canonical paths of the project's OTHER packed `.wgsl`
/// assets to their source text: `#import` directives resolve against it with
/// the same relative-path rules the engine preprocessor uses everywhere
/// else. An import that does not name a packed `.wgsl` asset is an error —
/// packed shaders cannot import sources that will not exist at runtime.
///
/// Errors carry naga diagnostics rewritten to original `[file:line]` spans.
pub fn validate_wgsl_source(
    virtual_path: &str,
    source: &str,
    imports: &BTreeMap<String, String>,
) -> Result<(), String> {
    compose_project_shader(
        &ProjectShaderSource {
            library_key: virtual_path.to_string(),
            virtual_path: virtual_path.to_string(),
            source: source.to_string(),
        },
        imports,
    )
    .map(|_| ())
}

/// Compose the exact vfx `particle_sim` variant requested by packed content.
///
/// Rejects defines outside the `MOD_*` universe up front: an unknown define
/// would silently compose to the base variant (its `#ifdef` never matches),
/// masking a corrupt or stale effect asset.
pub fn compose_particle_sim_variant(defines: &BTreeSet<String>) -> Result<ComposedVariant, String> {
    for define in defines {
        if !acacia_vfx::shader_registry::PARTICLE_SIM_DEFINE_UNIVERSE.contains(&define.as_str()) {
            return Err(format!(
                "unknown particle_sim define '{define}'; known defines: {}",
                acacia_vfx::shader_registry::PARTICLE_SIM_DEFINE_UNIVERSE.join(", ")
            ));
        }
    }

    acacia_shader::compose_variant(&acacia_vfx::shader_registry::PARTICLE_SIM, defines)
        .map_err(|error| error.to_string())
}

/// Compose the exact build-time shader variant derived from a particle effect's
/// modifiers.
pub fn compose_particle_effect_variant(
    effect: &acacia_vfx::ParticleEffect,
) -> Result<ComposedVariant, String> {
    let key = acacia_vfx::ParticleVariantKey::from_modifiers(&effect.modifiers);
    compose_particle_sim_variant(key.defines())
}

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

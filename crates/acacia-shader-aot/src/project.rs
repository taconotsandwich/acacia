//! Pack-time validation of project-side shader content: `.wgsl` assets and
//! the effect-derived vfx `particle_sim` define sets.

use std::collections::{BTreeMap, BTreeSet};

use acacia_shader::{
    content_key, preprocess, validate_composed_wgsl, ComposedVariant, InMemorySourceProvider,
    ShaderError,
};
use sha2::{Digest, Sha256};

pub const PUBLIC_SHADER_IMPORT_PREFIX: &str = "@acacia/";
pub const SURFACE_SHADER_IMPORT: &str = "@acacia/render/surface.wgsl";
pub const LIGHTING_SHADER_IMPORT: &str = "@acacia/render/lighting.wgsl";

const SURFACE_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render/surface.wgsl"
));
const LIGHTING_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render/lighting.wgsl"
));
const PUBLIC_SHADER_IMPORTS: &[(&str, &str)] = &[
    (SURFACE_SHADER_IMPORT, SURFACE_SHADER_SOURCE),
    (LIGHTING_SHADER_IMPORT, LIGHTING_SHADER_SOURCE),
];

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
    if shader.virtual_path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
        return Err(format!(
            "shader path '{}' uses the reserved '{PUBLIC_SHADER_IMPORT_PREFIX}' namespace",
            shader.virtual_path
        ));
    }

    let mut provider = InMemorySourceProvider::new();
    for (path, text) in PUBLIC_SHADER_IMPORTS {
        provider.insert(*path, *text);
    }
    for (path, text) in imports {
        if path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
            return Err(format!(
                "project shader import path '{path}' uses the reserved '{PUBLIC_SHADER_IMPORT_PREFIX}' namespace"
            ));
        }
        provider.insert(path.clone(), text.clone());
    }
    let defines = BTreeSet::new();
    let output =
        preprocess(&shader.virtual_path, &shader.source, &defines, &provider).map_err(|error| {
            match error {
                ShaderError::ImportNotFound { path } => {
                    missing_import_message(&shader.virtual_path, &path)
                }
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

/// Digest of the complete public project-shader ABI source surface.
///
/// The public modules are composed into every shader that imports them, so
/// their bytes already participate in that shader's AOT package identity.
/// This explicit digest lets material descriptors pin the same contract
/// without copying or separately versioning the WGSL layout declarations.
pub fn project_shader_abi_digest() -> [u8; 32] {
    let mut hasher = Sha256::new();
    hash_abi_field(&mut hasher, b"acacia-project-shader-abi-v1");
    for (path, source) in PUBLIC_SHADER_IMPORTS {
        hash_abi_field(&mut hasher, path.as_bytes());
        hash_abi_field(&mut hasher, source.as_bytes());
    }
    hasher.finalize().into()
}

fn hash_abi_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

fn missing_import_message(virtual_path: &str, import_path: &str) -> String {
    if import_path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
        format!(
            "shader '{virtual_path}': #import \"{import_path}\" does not name a public Acacia shader module"
        )
    } else {
        format!(
            "shader '{virtual_path}': #import \"{import_path}\" does not name a project .wgsl asset"
        )
    }
}

/// Validate one project `.wgsl` asset as it will be packed.
///
/// `virtual_path` is the asset's canonical project-relative path (it names
/// the file in diagnostics and anchors relative `#import` resolution).
/// `imports` maps the canonical paths of the project's OTHER packed `.wgsl`
/// assets to their source text: `#import` directives resolve against it with
/// the same relative-path rules the engine preprocessor uses everywhere
/// else. Reserved `@acacia/` imports resolve against the public engine shader
/// ABI. Any other import that does not name a packed `.wgsl` asset is an error.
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

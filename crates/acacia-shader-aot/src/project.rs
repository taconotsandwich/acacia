//! Pack-time validation of project-side shader content: `.wgsl` assets.

use std::collections::{BTreeMap, BTreeSet};

use acacia_shader::{
    ComposedVariant, InMemorySourceProvider, PreprocessOutput, ShaderError, content_key, preprocess,
    validate_composed_wgsl,
};
use sha2::{Digest, Sha256};

pub const PUBLIC_SHADER_IMPORT_PREFIX: &str = "@acacia/";
pub const CAMERA_SHADER_IMPORT: &str = "@acacia/render/camera.wgsl";
pub const SURFACE_SHADER_IMPORT: &str = "@acacia/render/surface.wgsl";
pub const LIGHTING_SHADER_IMPORT: &str = "@acacia/render/lighting.wgsl";
pub const UI_MATERIAL_SHADER_IMPORT: &str = "@acacia/ui/material.wgsl";

const CAMERA_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render/camera.wgsl"
));
const SURFACE_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render/surface.wgsl"
));
const LIGHTING_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render/lighting.wgsl"
));
const UI_MATERIAL_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/ui/material.wgsl"
));
const PUBLIC_SHADER_IMPORTS: &[(&str, &str)] = &[
    (CAMERA_SHADER_IMPORT, CAMERA_SHADER_SOURCE),
    (SURFACE_SHADER_IMPORT, SURFACE_SHADER_SOURCE),
    (LIGHTING_SHADER_IMPORT, LIGHTING_SHADER_SOURCE),
    (UI_MATERIAL_SHADER_IMPORT, UI_MATERIAL_SHADER_SOURCE),
    (
        "@acacia/render/environment.wgsl",
        include_str!("../../../shaders/public/render/environment.wgsl"),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectShaderSource {
    pub library_key: String,
    pub virtual_path: String,
    pub source: String,
}

/// Expand `#import` directives and preprocessor conditionals for one project
/// `.wgsl` source against `imports` and the public `@acacia/` shader ABI
/// modules, without running naga validation.
pub fn preprocess_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<PreprocessOutput, String> {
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
    preprocess(&shader.virtual_path, &shader.source, &defines, &provider).map_err(|error| match error {
        ShaderError::ImportNotFound { path } => missing_import_message(&shader.virtual_path, &path),
        other => format!("shader '{}': {other}", shader.virtual_path),
    })
}

pub fn compose_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<ComposedVariant, String> {
    let output = preprocess_project_shader(shader, imports)?;
    validate_composed_wgsl(&output.wgsl).map_err(|error| {
        format!(
            "shader '{}':\n{}",
            shader.virtual_path,
            output.source_map.rewrite_error(error.diagnostic())
        )
    })?;
    let defines = BTreeSet::new();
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
    hash_abi_field(&mut hasher, b"acacia-project-shader-abi");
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
        format!("shader '{virtual_path}': #import \"{import_path}\" does not name a public Acacia shader module")
    } else {
        format!("shader '{virtual_path}': #import \"{import_path}\" does not name a project .wgsl asset")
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

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

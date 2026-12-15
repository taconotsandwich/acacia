//! Pack-time validation of project-side shader content: `.wgsl` assets.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use acacia_shader::{
    ComposedVariant, InMemorySourceProvider, PreprocessOutput, ShaderError, content_key, preprocess,
    validate_composed_wgsl,
};
use sha2::{Digest, Sha256};

/// Why preprocessing, composing, or validating a project WGSL shader failed.
#[derive(Debug)]
pub enum ProjectShaderError {
    ReservedShaderPath {
        path: String,
    },
    ReservedImportPath {
        path: String,
    },
    MissingPublicImport {
        shader: String,
        import_path: String,
    },
    MissingProjectImport {
        shader: String,
        import_path: String,
    },
    Preprocess {
        shader: String,
        source: ShaderError,
    },
    WgslValidation {
        shader: String,
        diagnostic: String,
    },
}

impl fmt::Display for ProjectShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReservedShaderPath { path } => write!(
                f,
                "shader path '{path}' uses the reserved '{PUBLIC_SHADER_IMPORT_PREFIX}' namespace"
            ),
            Self::ReservedImportPath { path } => write!(
                f,
                "project shader import path '{path}' uses the reserved '{PUBLIC_SHADER_IMPORT_PREFIX}' namespace"
            ),
            Self::MissingPublicImport { shader, import_path } => write!(
                f,
                "shader '{shader}': #import \"{import_path}\" does not name a public Acacia shader module"
            ),
            Self::MissingProjectImport { shader, import_path } => write!(
                f,
                "shader '{shader}': #import \"{import_path}\" does not name a project .wgsl asset"
            ),
            Self::Preprocess { shader, source } => write!(f, "shader '{shader}': {source}"),
            Self::WgslValidation { shader, diagnostic } => write!(f, "shader '{shader}':\n{diagnostic}"),
        }
    }
}

impl std::error::Error for ProjectShaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Preprocess { source, .. } => Some(source),
            _ => None,
        }
    }
}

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
) -> Result<PreprocessOutput, ProjectShaderError> {
    if shader.virtual_path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
        return Err(ProjectShaderError::ReservedShaderPath {
            path: shader.virtual_path.clone(),
        });
    }

    let mut provider = InMemorySourceProvider::new();
    for (path, text) in PUBLIC_SHADER_IMPORTS {
        provider.insert(*path, *text);
    }
    for (path, text) in imports {
        if path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
            return Err(ProjectShaderError::ReservedImportPath { path: path.clone() });
        }
        provider.insert(path.clone(), text.clone());
    }
    let defines = BTreeSet::new();
    preprocess(&shader.virtual_path, &shader.source, &defines, &provider).map_err(|error| match error {
        ShaderError::ImportNotFound { path } => {
            if path.starts_with(PUBLIC_SHADER_IMPORT_PREFIX) {
                ProjectShaderError::MissingPublicImport {
                    shader: shader.virtual_path.clone(),
                    import_path: path,
                }
            } else {
                ProjectShaderError::MissingProjectImport {
                    shader: shader.virtual_path.clone(),
                    import_path: path,
                }
            }
        }
        source => ProjectShaderError::Preprocess {
            shader: shader.virtual_path.clone(),
            source,
        },
    })
}

pub fn compose_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<ComposedVariant, ProjectShaderError> {
    let output = preprocess_project_shader(shader, imports)?;
    validate_composed_wgsl(&output.wgsl).map_err(|error| ProjectShaderError::WgslValidation {
        shader: shader.virtual_path.clone(),
        diagnostic: output.source_map.rewrite_error(error.diagnostic()),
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
) -> Result<(), ProjectShaderError> {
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

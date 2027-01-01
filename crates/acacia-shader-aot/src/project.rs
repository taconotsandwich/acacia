//! Pack-time validation of project-side shader content: `.wgsl` assets.

use std::collections::{BTreeMap, BTreeSet};

use acacia_shader::{
    AuthoredComputeBinding, ComposedVariant, InMemorySourceProvider, PreprocessOutput, ShaderError,
    VariantValidationError, content_key, number_compute_inputs, preprocess, validate_composed_wgsl,
};
use sha2::{Digest, Sha256};

mod lit_sprite;
mod surface;

pub use surface::validate_surface_material_layout;

/// Why preprocessing, composing, or validating a project WGSL shader failed.
#[derive(Debug, thiserror::Error)]
pub enum ProjectShaderError {
    #[error(
        "shader path '{path}' uses the reserved '{prefix}' namespace",
        prefix = PUBLIC_SHADER_IMPORT_PREFIX
    )]
    ReservedShaderPath { path: String },
    #[error(
        "project shader import path '{path}' uses the reserved '{prefix}' namespace",
        prefix = PUBLIC_SHADER_IMPORT_PREFIX
    )]
    ReservedImportPath { path: String },
    #[error("shader '{shader}': #import \"{import_path}\" does not name a public Acacia shader module")]
    MissingPublicImport { shader: String, import_path: String },
    #[error("shader '{shader}': #import \"{import_path}\" does not name a project .wgsl asset")]
    MissingProjectImport { shader: String, import_path: String },
    #[error("shader '{shader}': {source}")]
    Preprocess {
        shader: String,
        #[source]
        source: ShaderError,
    },
    #[error("shader '{shader}':\n{diagnostic}")]
    WgslValidation { shader: String, diagnostic: String },
    #[error("shader '{shader}': {source}")]
    AuthoredBinding {
        shader: String,
        #[source]
        source: AuthoredComputeBinding,
    },
    /// The provider's file name cannot be written in an `#import` directive.
    #[error("shader '{path}': surface shader path cannot be quoted in a composition root")]
    UnquotableSurfacePath { path: String },
    #[error("shader '{shader}': unsupported authored surface variant {defines:?}")]
    UnsupportedSurfaceVariant { shader: String, defines: BTreeSet<String> },
    /// The engine side of a surface contract does not compose.
    #[error("surface contract: {source}")]
    SurfaceEngineSource {
        #[source]
        source: Box<VariantValidationError>,
    },
    #[error("shader '{shader}': surface provider declares reserved binding @group({group}) @binding({binding})")]
    ReservedSurfaceBinding { shader: String, group: u32, binding: u32 },
    #[error("shader '{shader}': surface providers cannot declare pass entry '{entry}'")]
    ReservedSurfaceEntry { shader: String, entry: String },
    #[error("surface provider '{path}' cannot define engine variant flag '{name}'")]
    ReservedSurfaceDefine { path: String, name: String },
    #[error("shader '{shader}': surface variants must keep one group 3 material layout; {defines:?} changes it")]
    SurfaceLayoutMismatch { shader: String, defines: BTreeSet<String> },
}

pub const PUBLIC_SHADER_IMPORT_PREFIX: &str = "@acacia/";
pub const CAMERA_SHADER_IMPORT: &str = "@acacia/render/camera.wgsl";
pub const SURFACE_SHADER_IMPORT: &str = "@acacia/render/surface.wgsl";
pub const LIGHTING_SHADER_IMPORT: &str = "@acacia/render/lighting.wgsl";
pub const UI_MATERIAL_SHADER_IMPORT: &str = "@acacia/ui/material.wgsl";
pub const SPRITE_MATERIAL_SHADER_IMPORT: &str = "@acacia/render2d/sprite_material.wgsl";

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
const SPRITE_MATERIAL_SHADER_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../shaders/public/render2d/sprite_material.wgsl"
));
const PUBLIC_SHADER_IMPORTS: &[(&str, &str)] = &[
    (CAMERA_SHADER_IMPORT, CAMERA_SHADER_SOURCE),
    (SURFACE_SHADER_IMPORT, SURFACE_SHADER_SOURCE),
    (LIGHTING_SHADER_IMPORT, LIGHTING_SHADER_SOURCE),
    (UI_MATERIAL_SHADER_IMPORT, UI_MATERIAL_SHADER_SOURCE),
    (SPRITE_MATERIAL_SHADER_IMPORT, SPRITE_MATERIAL_SHADER_SOURCE),
    (
        "@acacia/render/environment.wgsl",
        include_str!("../../../shaders/public/render/environment.wgsl"),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectShaderSource {
    /// Surface providers compose with engine-owned passes; None keeps explicit entries.
    pub surface: Option<acacia_shader::SurfaceShaderContract>,
    pub library_key: String,
    pub virtual_path: String,
    pub source: String,
}

impl ProjectShaderSource {
    /// Every define set the shader is compiled with, the plain set first.
    pub fn define_sets(&self) -> &'static [&'static [&'static str]] {
        self.surface.map_or(&[&[]], |contract| contract.define_sets)
    }
}

/// Expand `#import` directives and preprocessor conditionals for the variant
/// `defines` selects of one project `.wgsl` source, against `imports` and the
/// public `@acacia/` shader ABI modules, without running naga validation.
///
/// A surface provider expands between the engine modules its contract names.
pub fn preprocess_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
    defines: &BTreeSet<String>,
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
    let (root_path, root_source) = match shader.surface {
        Some(contract) => surface::composition_root(shader, contract, &mut provider)?,
        None => (shader.virtual_path.clone(), shader.source.clone()),
    };
    let mut output = preprocess(&root_path, &root_source, defines, &provider).map_err(|error| match error {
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
    })?;
    if let Some(contract) = shader.surface {
        output.dependencies.remove(&root_path);
        surface::validate_defines(shader, contract, imports, &output.dependencies)?;
    }
    Ok(output)
}

pub fn compose_project_shader(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<ComposedVariant, ProjectShaderError> {
    compose_project_shader_variant(shader, imports, &BTreeSet::new())
}

/// Compose and validate the variant `defines` selects, holding a surface
/// provider to its contract. A sprite shader also gets the entry points that
/// draw it into the lit 2D targets.
pub fn compose_project_shader_variant(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
    defines: &BTreeSet<String>,
) -> Result<ComposedVariant, ProjectShaderError> {
    let mut output = preprocess_project_shader(shader, imports, defines)?;
    if shader.surface.is_none() {
        number_compute_inputs(&mut output, |file| file.starts_with(PUBLIC_SHADER_IMPORT_PREFIX)).map_err(|source| {
            ProjectShaderError::AuthoredBinding {
                shader: shader.virtual_path.clone(),
                source,
            }
        })?;
    }
    validate_composed_wgsl(&output.wgsl).map_err(|error| ProjectShaderError::WgslValidation {
        shader: shader.virtual_path.clone(),
        diagnostic: output.source_map.rewrite_error(error.diagnostic()),
    })?;
    if let Some(contract) = shader.surface {
        surface::validate_composition(shader, contract, &output.wgsl, defines)?;
    }
    let is_sprite = output.dependencies.contains(SPRITE_MATERIAL_SHADER_IMPORT);
    let wgsl = match is_sprite.then(|| lit_sprite::with_lit_entries(&output.wgsl)).flatten() {
        Some(lit) => {
            validate_composed_wgsl(&lit).map_err(|error| ProjectShaderError::WgslValidation {
                shader: shader.virtual_path.clone(),
                diagnostic: error.diagnostic().to_owned(),
            })?;
            lit
        }
        None => output.wgsl,
    };
    Ok(ComposedVariant {
        set_name: shader.library_key.clone(),
        content_key: content_key(&wgsl, defines),
        defines: defines.clone(),
        wgsl,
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
            surface: None,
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

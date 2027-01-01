//! What a material shader's property list declares in the WGSL it draws with.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use acacia_core::AssetId;
use acacia_render::material::{MaterialPropertyKind, MaterialShaderDescriptor};
use acacia_shader::{MaterialInputType, MaterialInputs, refuse_authored_material_bindings};
use acacia_shader_aot::{ProjectShaderError, ProjectShaderSource, preprocess_project_shader};

use crate::material_shader::{MaterialShaderCompileError, MaterialShaderDomain};
use crate::project::ProjectShaderInput;
use crate::surfaces::SurfaceProviders;

/// The inputs the property and sampler lists of `descriptor` declare.
pub(crate) fn material_inputs(
    descriptor: &MaterialShaderDescriptor,
) -> Result<MaterialInputs, MaterialShaderCompileError> {
    let (domain, is_surface) = match descriptor.render.explicit_passes() {
        Some(passes) => (MaterialShaderDomain::of(passes)?, false),
        None => (MaterialShaderDomain::Scene3D, true),
    };
    let properties = descriptor.properties.iter().map(|property| {
        let ty = match property.kind {
            MaterialPropertyKind::Float => MaterialInputType::Float,
            MaterialPropertyKind::Vec2 => MaterialInputType::Vec2,
            MaterialPropertyKind::Vec3 => MaterialInputType::Vec3,
            MaterialPropertyKind::Vec4 | MaterialPropertyKind::Color => MaterialInputType::Vec4,
            MaterialPropertyKind::Int => MaterialInputType::Int,
            MaterialPropertyKind::UInt | MaterialPropertyKind::Bool => MaterialInputType::UInt,
            MaterialPropertyKind::Texture => MaterialInputType::Texture2D,
        };
        (property.shader_name(), ty)
    });
    let samplers = descriptor.samplers.iter().map(|sampler| sampler.name.as_str());
    Ok(MaterialInputs::new(
        domain.material_group(),
        is_surface,
        properties,
        samplers,
    )?)
}

/// The project source `shader` with `inputs` declared after it.
///
/// Refuses a source that declares one itself, in any project file it imports
/// too: the property list is the only list.
pub(crate) fn declare_inputs(
    shader: &ProjectShaderSource,
    inputs: &MaterialInputs,
    imports: &BTreeMap<String, String>,
) -> Result<ProjectShaderSource, MaterialShaderCompileError> {
    for path in project_files(shader, imports)? {
        let source = if path == shader.virtual_path {
            Some(&shader.source)
        } else {
            imports.get(&path)
        };
        if let Some(source) = source {
            refuse_authored_material_bindings(&path, source)?;
        }
    }
    Ok(ProjectShaderSource {
        source: inputs.declare_after(&shader.source),
        ..shader.clone()
    })
}

/// The files `shader` is composed from in any of its variants, its own
/// included, in path order.
fn project_files(
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, ProjectShaderError> {
    let mut files = BTreeSet::new();
    for defines in shader.define_sets() {
        let defines = defines.iter().map(|define| (*define).to_owned()).collect();
        files.extend(preprocess_project_shader(shader, imports, &defines)?.dependencies);
    }
    Ok(files)
}

/// Why a project shader has no usable inputs.
#[derive(Debug, thiserror::Error)]
enum DeclaredInputsError {
    #[error("the material shader '{material}' that lists its properties is not valid: {error}")]
    InvalidList { material: String, error: String },
    #[error(
        "the material shaders '{first}' and '{second}' list different properties or samplers; \
         every material shader of one WGSL file lists the same ones"
    )]
    DifferentLists { first: String, second: String },
}

struct DeclaredList {
    material: String,
    inputs: MaterialInputs,
}

/// The inputs every project shader that a material shader draws with has.
#[derive(Default)]
pub(crate) struct DeclaredInputs {
    by_shader: HashMap<AssetId, Result<DeclaredList, DeclaredInputsError>>,
    /// Inputs of the files those shaders import, by path, so that a file that
    /// reads them can be checked on its own.
    by_import: HashMap<String, MaterialInputs>,
}

impl DeclaredInputs {
    /// Read the lists of `materials`, each a material shader's path and
    /// descriptor.
    pub(crate) fn declared_by<'a>(
        materials: impl IntoIterator<Item = (&'a str, &'a MaterialShaderDescriptor)>,
    ) -> Self {
        let mut declared = Self::default();
        for (material, descriptor) in materials {
            let list = material_inputs(descriptor)
                .map(|inputs| DeclaredList {
                    material: material.to_owned(),
                    inputs,
                })
                .map_err(|error| DeclaredInputsError::InvalidList {
                    material: material.to_owned(),
                    error: error.to_string(),
                });
            match declared.by_shader.entry(descriptor.shader.id()) {
                Entry::Vacant(entry) => {
                    entry.insert(list);
                }
                Entry::Occupied(mut entry) => {
                    let Ok(second) = list else {
                        continue;
                    };
                    match entry.get() {
                        Ok(first) if first.inputs != second.inputs => {
                            let error = DeclaredInputsError::DifferentLists {
                                first: first.material.clone(),
                                second: second.material,
                            };
                            *entry.get_mut() = Err(error);
                        }
                        // One valid list is enough to draw with the shader; the
                        // material shader of the other one reports it.
                        Err(DeclaredInputsError::InvalidList { .. }) => {
                            *entry.get_mut() = Ok(second);
                        }
                        _ => {}
                    }
                }
            }
        }
        declared
    }

    /// Give the files `shaders` import the inputs of the first shader that
    /// imports them. A shader that does not preprocess reports that itself.
    pub(crate) fn add_imports(
        &mut self,
        shaders: &[&ProjectShaderInput],
        surfaces: &SurfaceProviders,
        imports: &BTreeMap<String, String>,
    ) {
        for shader in shaders {
            let Some(Ok(list)) = self.by_shader.get(&shader.asset_id) else {
                continue;
            };
            let Ok(surface) = surfaces.contract(shader.asset_id) else {
                continue;
            };
            let source = ProjectShaderSource {
                surface,
                library_key: String::new(),
                virtual_path: shader.virtual_path.clone(),
                source: shader.source.clone(),
            };
            for file in project_files(&source, imports).unwrap_or_default() {
                self.by_import.entry(file).or_insert_with(|| list.inputs.clone());
            }
        }
    }

    /// `source`, the project shader `shader`, with its inputs declared, or as
    /// it is when no material shader draws with it.
    pub(crate) fn declare(
        &self,
        shader: AssetId,
        source: ProjectShaderSource,
        imports: &BTreeMap<String, String>,
    ) -> Result<ProjectShaderSource, String> {
        let inputs = match self.by_shader.get(&shader) {
            Some(Ok(list)) => &list.inputs,
            Some(Err(error)) => return Err(format!("shader '{}': {error}", source.virtual_path)),
            None => match self.by_import.get(&source.virtual_path) {
                Some(inputs) => inputs,
                None => return Ok(source),
            },
        };
        declare_inputs(&source, inputs, imports).map_err(|error| error.to_string())
    }
}

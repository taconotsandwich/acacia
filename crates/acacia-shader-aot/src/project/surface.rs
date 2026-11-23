//! Surface providers: project WGSL composed between engine-owned pass modules.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use acacia_shader::{InMemorySourceProvider, SurfaceShaderContract, compose_variant};

use super::{ProjectShaderError, ProjectShaderSource};
use crate::package::PreparedVariant;

const ENGINE_IMPORT_PREFIX: &str = "@acacia/engine/";
const MATERIAL_GROUP: u32 = 3;

/// The path and source of a root that imports the contract's shared modules,
/// the provider and the shared pass. Adds the provider and the engine modules
/// to `provider`.
pub(super) fn composition_root(
    shader: &ProjectShaderSource,
    contract: SurfaceShaderContract,
    provider: &mut InMemorySourceProvider,
) -> Result<(String, String), ProjectShaderError> {
    let file_name = shader
        .virtual_path
        .rsplit_once('/')
        .map_or(shader.virtual_path.as_str(), |(_, name)| name);
    if file_name.contains(['"', '\n', '\r']) {
        return Err(ProjectShaderError::UnquotableSurfacePath {
            path: shader.virtual_path.clone(),
        });
    }
    provider.insert(shader.virtual_path.clone(), shader.source.clone());
    for (path, source) in contract.trusted.includes {
        provider.insert(format!("{ENGINE_IMPORT_PREFIX}{path}"), *source);
    }
    let mut source = String::new();
    for import in contract.root_imports {
        source.push_str(&format!("#import \"{ENGINE_IMPORT_PREFIX}{import}\"\n"));
    }
    source.push_str(&format!(
        "#import \"./{file_name}\"\n#import \"{ENGINE_IMPORT_PREFIX}{}\"\n",
        contract.pass_import
    ));
    Ok((format!("{}.acacia-surface", shader.virtual_path), source))
}

/// Reject a provider, or a project module it imports, that defines a flag the
/// engine selects variants with.
pub(super) fn validate_defines(
    shader: &ProjectShaderSource,
    contract: SurfaceShaderContract,
    imports: &BTreeMap<String, String>,
    dependencies: &HashSet<String>,
) -> Result<(), ProjectShaderError> {
    for path in dependencies.iter().collect::<BTreeSet<_>>() {
        let source = if *path == shader.virtual_path {
            Some(&shader.source)
        } else {
            imports.get(path)
        };
        let Some(source) = source else {
            continue;
        };
        for line in source.lines() {
            let mut tokens = line.split_whitespace();
            if tokens.next() != Some("#define") {
                continue;
            }
            let Some(name) = tokens.next() else {
                continue;
            };
            if contract
                .reserved_variants
                .iter()
                .flat_map(|set| set.define_sets)
                .any(|set| set.contains(&name))
            {
                return Err(ProjectShaderError::ReservedSurfaceDefine {
                    path: path.clone(),
                    name: name.to_owned(),
                });
            }
        }
    }
    Ok(())
}

/// Hold one composed variant to its contract: a define set the contract lists,
/// and outside the material group only the engine's own bindings and entries.
pub(super) fn validate_composition(
    shader: &ProjectShaderSource,
    contract: SurfaceShaderContract,
    wgsl: &str,
    defines: &BTreeSet<String>,
) -> Result<(), ProjectShaderError> {
    if !contract
        .define_sets
        .iter()
        .any(|set| set.len() == defines.len() && set.iter().all(|flag| defines.contains(*flag)))
    {
        return Err(ProjectShaderError::UnsupportedSurfaceVariant {
            shader: shader.virtual_path.clone(),
            defines: defines.clone(),
        });
    }
    let engine =
        compose_variant(&contract.trusted, defines).map_err(|source| ProjectShaderError::SurfaceEngineSource {
            source: Box::new(source),
        })?;
    let engine = parse_module(contract.trusted.name, &engine.wgsl)?;
    let composed = parse_module(&shader.virtual_path, wgsl)?;
    for (_, variable) in composed.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group == MATERIAL_GROUP {
            continue;
        }
        if !engine.global_variables.iter().any(|(_, trusted)| {
            trusted.binding == Some(binding) && trusted.name == variable.name && trusted.space == variable.space
        }) {
            return Err(ProjectShaderError::ReservedSurfaceBinding {
                shader: shader.virtual_path.clone(),
                group: binding.group,
                binding: binding.binding,
            });
        }
    }
    for entry in &composed.entry_points {
        if !engine
            .entry_points
            .iter()
            .any(|trusted| trusted.name == entry.name && trusted.stage == entry.stage)
        {
            return Err(ProjectShaderError::ReservedSurfaceEntry {
                shader: shader.virtual_path.clone(),
                entry: entry.name.clone(),
            });
        }
    }
    Ok(())
}

fn parse_module(shader: &str, wgsl: &str) -> Result<naga::Module, ProjectShaderError> {
    naga::front::wgsl::parse_str(wgsl).map_err(|error| ProjectShaderError::WgslValidation {
        shader: shader.to_owned(),
        diagnostic: error.emit_to_string(wgsl),
    })
}

/// Check that every variant of a surface provider declares the same material
/// bindings, so that one bind group serves every engine pass.
pub fn validate_surface_material_layout<'a>(
    shader: &ProjectShaderSource,
    variants: impl IntoIterator<Item = &'a PreparedVariant>,
) -> Result<(), ProjectShaderError> {
    if shader.surface.is_none() {
        return Ok(());
    }
    let mut expected = None;
    for variant in variants {
        let layout = material_binding_shapes(&variant.module);
        if *expected.get_or_insert_with(|| layout.clone()) != layout {
            return Err(ProjectShaderError::SurfaceLayoutMismatch {
                shader: shader.virtual_path.clone(),
                defines: variant.key.defines.clone(),
            });
        }
    }
    Ok(())
}

fn material_binding_shapes(module: &naga::Module) -> Vec<(u32, String)> {
    let mut bindings = module
        .global_variables
        .iter()
        .filter_map(|(_, variable)| {
            let binding = variable.binding?;
            (binding.group == MATERIAL_GROUP).then(|| {
                (
                    binding.binding,
                    format!("{:?}: {}", variable.space, type_shape(module, variable.ty)),
                )
            })
        })
        .collect::<Vec<_>>();
    bindings.sort();
    bindings
}

fn type_shape(module: &naga::Module, ty: naga::Handle<naga::Type>) -> String {
    match &module.types[ty].inner {
        naga::TypeInner::Struct { members, span } => format!(
            "struct {span}: {:?}",
            members
                .iter()
                .map(|member| (&member.name, member.offset, type_shape(module, member.ty)))
                .collect::<Vec<_>>()
        ),
        naga::TypeInner::Array { base, size, stride } => {
            format!("array {size:?} {stride}: {}", type_shape(module, *base))
        }
        naga::TypeInner::BindingArray { base, size } => {
            format!("bindings {size:?}: {}", type_shape(module, *base))
        }
        inner => format!("{inner:?}"),
    }
}

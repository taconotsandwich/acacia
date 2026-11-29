//! Build-time shader compilation and graphics-content validation.
//!
//! Two graphics-content steps run during `acacia build`:
//!
//! * **One baked shader library** — engine variants and imported project WGSL
//!   are composed, validated, and compiled together. Runtime project roots are
//!   replaced by compact immutable shader assets; include-only WGSL remains a
//!   build input and is omitted from content groups.
//! * **Packed particle content** — every packed particle-effect document is
//!   decoded and validated ([`ParticleEffects`]); the particle kernels need no
//!   content-driven variants.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use super::BuildContext;
use super::content_group_assets::{ImportOutputIndex, editor_only_asset_ids};
use super::particle_validation::ParticleEffects;
use crate::error::BuildError as CliError;
#[cfg(feature = "acacia-rendering")]
use crate::platform::GraphicsBackend;
use acacia_core::AssetId;

/// Registry type name the shader importer stamps on build-input `.wgsl` assets.
const SHADER_TYPE_NAME: &str = "acacia.shader.shader";
/// Registry type names of authored material assets. acacia-build links
/// acacia-material only with the acacia-rendering3d package, so these are
/// literals, pinned to the material asset types by a test.
pub(super) const MATERIAL_INSTANCE_TYPE_NAME: &str = "acacia.material.materialinstance";
pub(super) const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
/// Catalog type name of authored particle-effect `.acaciadata` documents.
const PARTICLE_EFFECT_TYPE_NAME: &str = "acacia.vfx.particleeffect";

pub(super) fn is_particle_effect_type_name(type_name: &str) -> bool {
    type_name == PARTICLE_EFFECT_TYPE_NAME
}

/// Validate the engine shader corpus once per build. Cheap (CPU-only
/// compose + naga validate) and gated hard: a corpus failure fails the
/// build with the aggregated per-variant report.
#[cfg(all(test, feature = "acacia-rendering"))]
pub(super) fn step_validate_engine_shaders() -> Result<(), CliError> {
    eprintln!("validating engine shader corpus...");
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let report = acacia_shader_aot::validate_registries(&registry.registries)
        .map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  engine shader corpus ok: {report}");
    Ok(())
}

#[derive(Debug, Default)]
pub(super) struct ProjectShaders {
    runtime: HashMap<AssetId, Vec<u8>>,
    build_only: HashSet<AssetId>,
}

impl ProjectShaders {
    pub(super) fn packed_data(
        &self,
        id: AssetId,
        type_name: &str,
        imported: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, CliError> {
        if type_name != SHADER_TYPE_NAME
            && type_name != MATERIAL_SHADER_TYPE_NAME
            && type_name != MATERIAL_INSTANCE_TYPE_NAME
        {
            return Ok(Some(imported));
        }
        if let Some(data) = self.runtime.get(&id) {
            return Ok(Some(data.clone()));
        }
        if self.build_only.contains(&id) {
            return Ok(None);
        }
        Err(CliError::Other(format!(
            "authored shader asset {id} was not processed by the build-time shader compiler"
        )))
    }
}

#[derive(Debug)]
pub(super) struct ShaderBuildOutput {
    pub(super) library_path: Option<PathBuf>,
    pub(super) project_assets: ProjectShaders,
    /// The packed particle effects, for the emitter check after packing.
    pub(super) particle_effects: ParticleEffects,
}

pub(super) fn step_build_shader_library(ctx: &BuildContext) -> Result<ShaderBuildOutput, CliError> {
    let inputs = collect_project_shader_inputs(ctx)?;
    // acacia-build links the shader compiler only with the acacia-rendering
    // package; a project that enables it fails on a build without it.
    #[cfg(feature = "acacia-rendering")]
    if !ctx.is_server() && ctx.engine_packages.contains("acacia-rendering") {
        return bake_shader_library(ctx, inputs);
    }
    let mut build_only = inputs.source_ids.into_values().collect::<HashSet<_>>();
    build_only.extend(inputs.materials.ids());
    Ok(ShaderBuildOutput {
        library_path: None,
        project_assets: ProjectShaders {
            runtime: HashMap::new(),
            build_only,
        },
        particle_effects: inputs.particle_effects,
    })
}

#[cfg(feature = "acacia-rendering")]
fn bake_shader_library(
    ctx: &BuildContext,
    inputs: ProjectShaderInputs,
) -> Result<ShaderBuildOutput, CliError> {
    // A tool links wgpu next to the native backend and picks one when it
    // starts, so its library carries an artifact for each.
    let backends = ctx
        .target
        .linked_graphics_backends(ctx.manifest.project.kind)
        .into_iter()
        .map(|backend| match backend {
            GraphicsBackend::Wgpu => acacia_shader_aot::ShaderBackend::Wgpu,
            GraphicsBackend::Metal => acacia_shader_aot::ShaderBackend::Metal,
            GraphicsBackend::Ash => acacia_shader_aot::ShaderBackend::Ash,
        })
        .collect::<Vec<_>>();
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let engine_registries = acacia_shader_aot::player_shader_registries(
        &registry.groups,
        ctx.engine_packages.enabled(),
    );

    let names = backends
        .iter()
        .map(|backend| backend.name())
        .collect::<Vec<_>>();
    eprintln!("  backend: {}", names.join(", "));
    let (library, built_project) = acacia_shader_aot::build_player_shader_library(
        &engine_registries,
        &inputs.sources,
        &[],
        &backends,
        ctx.process_deadline,
        &|| {
            ctx.process_cancellation
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        },
    )
    .map_err(CliError::from)?;
    let mut project_assets = ProjectShaders::default();
    for built in built_project {
        let id = inputs
            .source_ids
            .get(&built.library_key)
            .copied()
            .ok_or_else(|| {
                CliError::Other(format!(
                    "shader compiler returned unknown project key '{}'",
                    built.library_key
                ))
            })?;
        match built.asset {
            Some(asset) => {
                if asset.compute().is_some() && !ctx.engine_packages.contains("acacia-compute") {
                    return Err(CliError::Other(format!(
                        "project shader '{}' contains compute entry points but the project does not enable the 'acacia-compute' engine package",
                        built.library_key
                    )));
                }
                let encoded = asset
                    .encode()
                    .map_err(|error| CliError::Other(error.to_string()))?;
                project_assets.runtime.insert(id, encoded);
            }
            None => {
                project_assets.build_only.insert(id);
            }
        }
    }
    if project_assets.runtime.len() + project_assets.build_only.len() != inputs.sources.len() {
        return Err(CliError::Other(
            "build-time shader compiler did not classify every project shader".to_string(),
        ));
    }
    inputs
        .materials
        .compile(&inputs.sources, &mut project_assets)?;
    let variant_count = library.len();
    let encoded = library
        .encode()
        .map_err(|error| CliError::Other(error.to_string()))?;
    std::fs::create_dir_all(&ctx.build_dir)?;
    let path = ctx.build_dir.join("shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(encoded.as_slice()) {
        std::fs::write(&path, &encoded)?;
    }
    eprintln!(
        "  baked {variant_count} shader variants into {} bytes",
        encoded.len()
    );
    Ok(ShaderBuildOutput {
        library_path: Some(path),
        project_assets,
        particle_effects: inputs.particle_effects,
    })
}

/// The authored material shaders and instances of a build, compiled against
/// the project's WGSL. acacia-build links acacia-material only with the
/// acacia-rendering3d package; a build without it keeps material assets out
/// of the pack like any build-only asset, and fails if it has to compile one.
#[derive(Default)]
struct ProjectMaterials {
    #[cfg(feature = "acacia-rendering3d")]
    shaders: Vec<(AssetId, acacia_material::MaterialShaderDescriptor)>,
    #[cfg(feature = "acacia-rendering3d")]
    instances: Vec<(AssetId, acacia_material::MaterialInstanceDescriptor)>,
    /// Material assets, with their paths, that this build cannot decode.
    #[cfg(not(feature = "acacia-rendering3d"))]
    undecoded: Vec<(AssetId, String)>,
}

impl ProjectMaterials {
    /// Decode one imported material shader or instance. `path` names the
    /// asset in diagnostics.
    #[cfg(feature = "acacia-rendering3d")]
    fn insert(
        &mut self,
        id: AssetId,
        type_name: &str,
        path: &str,
        imported: &[u8],
    ) -> Result<(), CliError> {
        if type_name == MATERIAL_SHADER_TYPE_NAME {
            self.shaders
                .push((id, decode_material("material shader", id, path, imported)?));
        } else {
            self.instances.push((
                id,
                decode_material("material instance", id, path, imported)?,
            ));
        }
        Ok(())
    }

    #[cfg(not(feature = "acacia-rendering3d"))]
    fn insert(
        &mut self,
        id: AssetId,
        _type_name: &str,
        path: &str,
        _imported: &[u8],
    ) -> Result<(), CliError> {
        self.undecoded.push((id, path.to_string()));
        Ok(())
    }

    /// Order the materials by id, so the build is deterministic.
    fn sort(&mut self) {
        #[cfg(feature = "acacia-rendering3d")]
        {
            self.shaders.sort_by_key(|(id, _)| id.uuid());
            self.instances.sort_by_key(|(id, _)| id.uuid());
        }
        #[cfg(not(feature = "acacia-rendering3d"))]
        self.undecoded.sort_by_key(|(id, _)| id.uuid());
    }

    /// Every material asset, for a build that bakes no shader library.
    #[cfg(feature = "acacia-rendering3d")]
    fn ids(&self) -> Vec<AssetId> {
        self.shaders
            .iter()
            .map(|(id, _)| *id)
            .chain(self.instances.iter().map(|(id, _)| *id))
            .collect()
    }

    #[cfg(not(feature = "acacia-rendering3d"))]
    fn ids(&self) -> Vec<AssetId> {
        self.undecoded.iter().map(|(id, _)| *id).collect()
    }

    #[cfg(all(feature = "acacia-rendering", not(feature = "acacia-rendering3d")))]
    fn compile(
        &self,
        _sources: &[acacia_shader_aot::ProjectShaderSource],
        _project_assets: &mut ProjectShaders,
    ) -> Result<(), CliError> {
        match self.undecoded.first() {
            Some((id, path)) => Err(CliError::Other(format!(
                "material asset '{path}' ({id}) needs the acacia-rendering3d engine package, which this build does not compile"
            ))),
            None => Ok(()),
        }
    }

    /// Compile every material shader against its WGSL source, then every
    /// material instance against its compiled shader.
    #[cfg(feature = "acacia-rendering3d")]
    fn compile(
        &self,
        sources: &[acacia_shader_aot::ProjectShaderSource],
        project_assets: &mut ProjectShaders,
    ) -> Result<(), CliError> {
        let imports = sources
            .iter()
            .map(|source| (source.virtual_path.clone(), source.source.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut compiled_material_shaders = HashMap::new();
        for (id, descriptor) in &self.shaders {
            let library_key = format!("project://{}", descriptor.shader.id());
            let source = sources
                .iter()
                .find(|source| source.library_key == library_key)
                .ok_or_else(|| {
                    CliError::Other(format!(
                        "material shader {id} references WGSL asset {} that is not packed for this target",
                        descriptor.shader.id()
                    ))
                })?;
            let compiled = acacia_rendering3d_shader_aot::compile_material_shader_descriptor(
                descriptor, source, &imports,
            )
            .map_err(|error| CliError::Other(format!("material shader {id}: {error}")))?;
            let value = acacia_binary::to_value(&compiled)
                .map_err(|error| CliError::Other(error.to_string()))?;
            project_assets
                .runtime
                .insert(*id, acacia_binary::binary_value::encode(&value)?);
            compiled_material_shaders.insert(*id, compiled);
        }
        for (id, descriptor) in &self.instances {
            let shader_id = descriptor.shader.id();
            let shader = compiled_material_shaders.get(&shader_id).ok_or_else(|| {
                CliError::Other(format!(
                    "material instance {id} references material shader {shader_id} that is not packed for this target"
                ))
            })?;
            let compiled = acacia_rendering3d_shader_aot::compile_material_instance_descriptor(
                descriptor, shader_id, shader,
            )
            .map_err(|error| CliError::Other(format!("material instance {id}: {error}")))?;
            let value = acacia_binary::to_value(compiled)
                .map_err(|error| CliError::Other(error.to_string()))?;
            project_assets
                .runtime
                .insert(*id, acacia_binary::binary_value::encode(&value)?);
        }
        Ok(())
    }
}

struct ProjectShaderInputs {
    #[cfg(feature = "acacia-rendering")]
    sources: Vec<acacia_shader_aot::ProjectShaderSource>,
    source_ids: BTreeMap<String, AssetId>,
    particle_effects: ParticleEffects,
    materials: ProjectMaterials,
}

fn collect_project_shader_inputs(ctx: &BuildContext) -> Result<ProjectShaderInputs, CliError> {
    let target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load(&ctx.project_dir, &target)?;
    let registry = output_index.registry();
    let excluded = editor_only_asset_ids(registry, &output_index)?;
    #[cfg(feature = "acacia-rendering")]
    let mut sources = Vec::new();
    let mut source_ids = BTreeMap::new();
    let mut particle_effects = ParticleEffects::default();
    let mut materials = ProjectMaterials::default();
    for entry in registry.all_entries() {
        if excluded.contains(&entry.id()) {
            continue;
        }
        let type_name = entry.type_name();
        if type_name != SHADER_TYPE_NAME
            && type_name != MATERIAL_SHADER_TYPE_NAME
            && type_name != MATERIAL_INSTANCE_TYPE_NAME
            && !is_particle_effect_type_name(type_name)
        {
            continue;
        }
        let Some(imported) = output_index.read(entry.id())? else {
            continue;
        };
        let key = entry.key();
        if type_name == SHADER_TYPE_NAME {
            let library_key = format!("project://{}", entry.id());
            source_ids.insert(library_key.clone(), entry.id());
            #[cfg(feature = "acacia-rendering")]
            sources.push(acacia_shader_aot::ProjectShaderSource {
                library_key,
                virtual_path: virtual_path(key.as_str()),
                source: String::from_utf8(imported).map_err(|error| {
                    CliError::Other(format!(
                        "shader asset '{}' ({}) is not valid UTF-8: {error}",
                        key,
                        entry.id()
                    ))
                })?,
            });
        } else if is_particle_effect_type_name(type_name) {
            particle_effects.decode(entry.id(), virtual_path(key.as_str()), &imported)?;
        } else {
            materials.insert(
                entry.id(),
                type_name,
                &virtual_path(key.as_str()),
                &imported,
            )?;
        }
    }
    #[cfg(feature = "acacia-rendering")]
    sources.sort_by(|left, right| left.library_key.cmp(&right.library_key));
    materials.sort();
    Ok(ProjectShaderInputs {
        #[cfg(feature = "acacia-rendering")]
        sources,
        source_ids,
        particle_effects,
        materials,
    })
}

/// Decode one imported material asset. `kind` and `path` name it in
/// diagnostics.
#[cfg(feature = "acacia-rendering3d")]
fn decode_material<T: serde::de::DeserializeOwned>(
    kind: &str,
    id: AssetId,
    path: &str,
    imported: &[u8],
) -> Result<T, CliError> {
    let value = acacia_binary::binary_value::decode(imported).map_err(|error| {
        CliError::Other(format!(
            "{kind} '{path}' ({id}) failed to decode imported binary output: {error}"
        ))
    })?;
    acacia_binary::from_value(value)
        .map_err(|error| CliError::Other(format!("{kind} '{path}' ({id}) is invalid: {error}")))
}

/// Canonical project-relative path for diagnostics and `#import` resolution:
/// the asset key with its `scheme://` prefix stripped (e.g.
/// `project://assets/shaders/a.wgsl` -> `assets/shaders/a.wgsl`).
fn virtual_path(key: &str) -> String {
    match key.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        None => key.to_string(),
    }
}

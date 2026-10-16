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

use super::content_group_assets::{editor_only_graph_view_asset_ids, ImportOutputIndex};
use super::particle_validation::ParticleEffects;
use super::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::GraphicsBackend;
use acacia_core::{Asset, AssetId};

/// Registry type name the shader importer stamps on build-input `.wgsl` assets.
const SHADER_TYPE_NAME: &str = "acacia.shader.shader";
const MATERIAL_INSTANCE_TYPE_NAME: &str = <acacia_material::MaterialInstance as Asset>::TYPE_NAME;
const MATERIAL_SHADER_TYPE_NAME: &str = <acacia_material::MaterialShader as Asset>::TYPE_NAME;
/// Catalog type name of authored particle-effect `.acaciadata` documents.
const PARTICLE_EFFECT_TYPE_NAME: &str = "acacia.vfx.particleeffect";

pub(super) fn is_particle_effect_type_name(type_name: &str) -> bool {
    type_name == PARTICLE_EFFECT_TYPE_NAME
}

/// Validate the engine shader corpus once per build. Cheap (CPU-only
/// compose + naga validate) and gated hard: a corpus failure fails the
/// build with the aggregated per-variant report.
#[cfg(test)]
pub(super) fn step_validate_engine_shaders() -> Result<(), CliError> {
    eprintln!("validating engine shader corpus...");
    let report =
        acacia_shader_aot::validate_engine_corpus().map_err(|e| CliError::Other(e.to_string()))?;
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
    if ctx.is_server() || !ctx.engine_packages.contains("acacia-rendering") {
        let mut build_only = inputs.source_ids.into_values().collect::<HashSet<_>>();
        build_only.extend(inputs.material_shaders.into_iter().map(|(id, _)| id));
        build_only.extend(inputs.material_instances.into_iter().map(|(id, _)| id));
        return Ok(ShaderBuildOutput {
            library_path: None,
            project_assets: ProjectShaders {
                runtime: HashMap::new(),
                build_only,
            },
            particle_effects: inputs.particle_effects,
        });
    }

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
    let engine_registries =
        acacia_shader_aot::player_shader_registries(ctx.engine_packages.enabled());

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
    let imports = inputs
        .sources
        .iter()
        .map(|source| (source.virtual_path.clone(), source.source.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut compiled_material_shaders = HashMap::new();
    for (id, descriptor) in &inputs.material_shaders {
        let library_key = format!("project://{}", descriptor.shader.id());
        let source = inputs
            .sources
            .iter()
            .find(|source| source.library_key == library_key)
            .ok_or_else(|| {
                CliError::Other(format!(
                    "material shader {id} references WGSL asset {} that is not packed for this target",
                    descriptor.shader.id()
                ))
            })?;
        let compiled =
            acacia_shader_aot::compile_material_shader_descriptor(descriptor, source, &imports)
                .map_err(|error| CliError::Other(format!("material shader {id}: {error}")))?;
        let value = acacia_binary::to_value(&compiled)
            .map_err(|error| CliError::Other(error.to_string()))?;
        project_assets
            .runtime
            .insert(*id, acacia_binary::binary_value::encode(&value));
        compiled_material_shaders.insert(*id, compiled);
    }
    for (id, descriptor) in &inputs.material_instances {
        let shader_id = descriptor.shader.id();
        let shader = compiled_material_shaders.get(&shader_id).ok_or_else(|| {
            CliError::Other(format!(
                "material instance {id} references material shader {shader_id} that is not packed for this target"
            ))
        })?;
        let compiled =
            acacia_shader_aot::compile_material_instance_descriptor(descriptor, shader_id, shader)
                .map_err(|error| CliError::Other(format!("material instance {id}: {error}")))?;
        let value = acacia_binary::to_value(compiled)
            .map_err(|error| CliError::Other(error.to_string()))?;
        project_assets
            .runtime
            .insert(*id, acacia_binary::binary_value::encode(&value));
    }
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

struct ProjectShaderInputs {
    sources: Vec<acacia_shader_aot::ProjectShaderSource>,
    source_ids: BTreeMap<String, AssetId>,
    particle_effects: ParticleEffects,
    material_shaders: Vec<(AssetId, acacia_material::MaterialShaderDescriptor)>,
    material_instances: Vec<(AssetId, acacia_material::MaterialInstanceDescriptor)>,
}

fn collect_project_shader_inputs(ctx: &BuildContext) -> Result<ProjectShaderInputs, CliError> {
    let target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load(&ctx.project_dir, &target)?;
    let registry = output_index.registry();
    let excluded = editor_only_graph_view_asset_ids(registry, &output_index)?;
    let mut sources = Vec::new();
    let mut source_ids = BTreeMap::new();
    let mut particle_effects = ParticleEffects::default();
    let mut material_shaders = Vec::new();
    let mut material_instances = Vec::new();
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
            let source = String::from_utf8(imported).map_err(|error| {
                CliError::Other(format!(
                    "shader asset '{}' ({}) is not valid UTF-8: {error}",
                    key,
                    entry.id()
                ))
            })?;
            let library_key = format!("project://{}", entry.id());
            source_ids.insert(library_key.clone(), entry.id());
            sources.push(acacia_shader_aot::ProjectShaderSource {
                library_key,
                virtual_path: virtual_path(key.as_str()),
                source,
            });
        } else if is_particle_effect_type_name(type_name) {
            let value = acacia_binary::binary_value::decode(&imported).map_err(|error| {
                CliError::Other(format!(
                    "particle effect '{}' ({}) failed to decode imported binary output: {error}",
                    virtual_path(key.as_str()),
                    entry.id()
                ))
            })?;
            let effect = acacia_vfx::decode_effect(value)
                .map_err(|error| {
                    CliError::Other(format!(
                        "particle effect '{}' ({}) failed to decode imported binary output: {error}",
                        virtual_path(key.as_str()),
                        entry.id()
                    ))
                })?
                .effect;
            particle_effects.insert(entry.id(), virtual_path(key.as_str()), effect)?;
        } else if type_name == MATERIAL_SHADER_TYPE_NAME {
            let value = acacia_binary::binary_value::decode(&imported).map_err(|error| {
                CliError::Other(format!(
                    "material shader '{}' ({}) failed to decode imported binary output: {error}",
                    virtual_path(key.as_str()),
                    entry.id()
                ))
            })?;
            let descriptor: acacia_material::MaterialShaderDescriptor =
                acacia_binary::from_value(value).map_err(|error| {
                    CliError::Other(format!(
                        "material shader '{}' ({}) is invalid: {error}",
                        virtual_path(key.as_str()),
                        entry.id()
                    ))
                })?;
            material_shaders.push((entry.id(), descriptor));
        } else {
            let value = acacia_binary::binary_value::decode(&imported).map_err(|error| {
                CliError::Other(format!(
                    "material instance '{}' ({}) failed to decode imported binary output: {error}",
                    virtual_path(key.as_str()),
                    entry.id()
                ))
            })?;
            let descriptor: acacia_material::MaterialInstanceDescriptor =
                acacia_binary::from_value(value).map_err(|error| {
                    CliError::Other(format!(
                        "material instance '{}' ({}) is invalid: {error}",
                        virtual_path(key.as_str()),
                        entry.id()
                    ))
                })?;
            material_instances.push((entry.id(), descriptor));
        }
    }
    sources.sort_by(|left, right| left.library_key.cmp(&right.library_key));
    material_shaders.sort_by_key(|(id, _)| id.uuid());
    material_instances.sort_by_key(|(id, _)| id.uuid());
    Ok(ProjectShaderInputs {
        sources,
        source_ids,
        particle_effects,
        material_shaders,
        material_instances,
    })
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

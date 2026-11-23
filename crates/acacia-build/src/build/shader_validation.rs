//! Build-time shader library assembly and graphics-content validation.
//!
//! Two graphics-content steps run during `acacia build`:
//!
//! * **One baked shader library** — engine variants are compiled and merged
//!   with the project shader library produced by the import pipeline's Stage 2
//!   compiler.
//! * **Packed particle content** — every packed particle-effect document is
//!   decoded and validated ([`ParticleEffects`]); the particle kernels need no
//!   content-driven variants.

use std::collections::HashSet;
#[cfg(feature = "acacia-rendering")]
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[cfg(feature = "acacia-rendering")]
use acacia_asset::ProjectImportStore;
use acacia_asset::{CompiledOutput, CompiledOutputState, ImportTarget};
use acacia_core::AssetId;
#[cfg(feature = "acacia-rendering")]
use acacia_loader::RendererManifest;
#[cfg(feature = "acacia-rendering")]
use acacia_render::material::{MaterialPassTag, MaterialShader};

use super::BuildContext;
use super::content_group_assets::{ImportOutputIndex, editor_only_asset_ids};
#[cfg(feature = "acacia-rendering")]
use super::import_lifetime::import_store_error;
use super::particle_validation::ParticleEffects;
#[cfg(feature = "acacia-rendering")]
use crate::error::CompiledShaderFailure;
use crate::error::{BuildError, ContentGroupBuildError, ShaderBuildError};

/// Registry type name the shader importer stamps on build-input `.wgsl` assets.
pub(super) const SHADER_TYPE_NAME: &str = "acacia.shader.shader";
/// Registry type names of authored material assets. acacia-build links
/// acacia-render only with the acacia-rendering package, so these are
/// literals, pinned to the material asset types by a test.
pub(super) const MATERIAL_INSTANCE_TYPE_NAME: &str = "acacia.material.materialinstance";
pub(super) const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
/// Catalog type name of authored particle-effect `.acaciadata` documents.
const PARTICLE_EFFECT_TYPE_NAME: &str = "acacia.vfx.particleeffect";

pub(super) fn is_particle_effect_type_name(type_name: &str) -> bool {
    type_name == PARTICLE_EFFECT_TYPE_NAME
}

fn is_project_material_type(type_name: &str) -> bool {
    matches!(
        type_name,
        SHADER_TYPE_NAME | MATERIAL_SHADER_TYPE_NAME | MATERIAL_INSTANCE_TYPE_NAME
    )
}

/// Validate the engine shader corpus once per build. Cheap (CPU-only
/// compose + naga validate) and gated hard: a corpus failure fails the
/// build with the aggregated per-variant report.
#[cfg(all(test, feature = "acacia-rendering"))]
pub(super) fn step_validate_engine_shaders() -> Result<(), BuildError> {
    eprintln!("validating engine shader corpus...");
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let report = acacia_shader_aot::validate_registries(&registry.registries).map_err(ShaderBuildError::from)?;
    eprintln!("  engine shader corpus ok: {report}");
    Ok(())
}

#[derive(Debug)]
pub(super) struct ShaderBuildOutput {
    pub(super) library_path: Option<PathBuf>,
    /// The packed particle effects, for the emitter check after packing.
    pub(super) particle_effects: ParticleEffects,
    /// The pass tags of the baked material shaders, each with the paths of
    /// the material shaders that author it.
    #[cfg(feature = "acacia-rendering")]
    pub(super) material_pass_tags: BTreeMap<MaterialPassTag, BTreeSet<String>>,
}

pub(super) fn step_build_shader_library(ctx: &BuildContext) -> Result<ShaderBuildOutput, BuildError> {
    let _span = tracing::info_span!(
        target: "acacia::build",
        "step_build_shader_library",
        target = ctx.target.as_str(),
    )
    .entered();
    let target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load_with_ignore(&ctx.project_dir, &target, &ctx.project_ignore)?;
    let mut excluded = editor_only_asset_ids(output_index.registry(), &output_index)?;
    excluded.extend(output_index.ignored_asset_ids().iter().copied());
    let particle_effects = collect_particle_effects(&output_index, &excluded)?;

    // acacia-build links the shader compiler only with the acacia-rendering
    // package; a project that enables it fails on a build without it.
    #[cfg(feature = "acacia-rendering")]
    if ctx.runtime_includes("acacia-rendering") {
        return bake_shader_library(ctx, &target, &output_index, &excluded, particle_effects);
    }

    #[cfg(feature = "acacia-rendering")]
    if ctx.engine_packages.contains("acacia-rendering") {
        let allow_compute = ctx.engine_packages.contains("acacia-compute");
        let inputs = acacia_import::collect_project_material_inputs(
            output_index.store(),
            &target,
            &[],
            allow_compute,
            has_surface_passes(ctx),
        )
        .map_err(import_store_error)?;
        if !inputs.manifest_up_to_date {
            return Err(missing_stage2_compilation_error(&target));
        }
    }

    verify_build_only_project_materials(&target, &output_index, &excluded)?;
    Ok(ShaderBuildOutput {
        library_path: None,
        particle_effects,
        #[cfg(feature = "acacia-rendering")]
        material_pass_tags: BTreeMap::new(),
    })
}

/// Whether the project has the engine package whose passes draw authored
/// surface materials.
#[cfg(feature = "acacia-rendering")]
fn has_surface_passes(ctx: &BuildContext) -> bool {
    ctx.engine_packages.contains("acacia-rendering3d")
}

fn missing_stage2_compilation_error(target: &ImportTarget) -> BuildError {
    ShaderBuildError::MissingStage2Compilation {
        target: target.cache_key().to_owned(),
    }
    .into()
}

#[cfg(feature = "acacia-rendering")]
fn bake_shader_library(
    ctx: &BuildContext,
    target: &ImportTarget,
    output_index: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
    particle_effects: ParticleEffects,
) -> Result<ShaderBuildOutput, BuildError> {
    // A tool links wgpu next to the native backend and picks one when it
    // starts, so its library carries an artifact for each.
    let backends = ctx.target.linked_graphics_backends(ctx.manifest.project.kind);
    let allow_compute = ctx.engine_packages.contains("acacia-compute");
    let inputs = acacia_import::collect_project_material_inputs(
        output_index.store(),
        target,
        &backends,
        allow_compute,
        has_surface_passes(ctx),
    )
    .map_err(import_store_error)?;
    if !inputs.manifest_up_to_date {
        return Err(missing_stage2_compilation_error(target));
    }

    let (project_library, material_pass_tags) = if inputs.is_empty() {
        (acacia_shader::ShaderLibrary::new(), BTreeMap::new())
    } else {
        let library = load_stage2_project_library(output_index.store(), target, excluded, allow_compute)?;
        eprintln!(
            "  project shaders: reused Stage 2 shader library ({} variants)",
            library.len()
        );
        (library, material_pass_tags(output_index.store(), target, excluded)?)
    };

    let should_cancel = || {
        ctx.process_cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    };

    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let engine_registries =
        acacia_shader_aot::player_shader_registries(&registry.groups, ctx.engine_packages.enabled());

    let names = backends.iter().map(|backend| backend.name()).collect::<Vec<_>>();
    eprintln!("  backend: {}", names.join(", "));
    let (mut library, _) = acacia_shader_aot::build_player_shader_library(
        &engine_registries,
        &[],
        &[],
        &backends,
        ctx.process_deadline,
        &should_cancel,
    )
    .map_err(BuildError::from)?;
    library.merge_from(&project_library).map_err(ShaderBuildError::from)?;

    let variant_count = library.len();
    let encoded = library.encode().map_err(ShaderBuildError::from)?;
    std::fs::create_dir_all(ctx.paths.product_dir())?;
    let path = ctx.paths.shader_library();
    if std::fs::read(&path).ok().as_deref() != Some(encoded.as_slice()) {
        std::fs::write(&path, &encoded)?;
    }
    eprintln!("  baked {variant_count} shader variants into {} bytes", encoded.len());
    Ok(ShaderBuildOutput {
        library_path: Some(path),
        particle_effects,
        material_pass_tags,
    })
}

/// The pass tags of the ready compiled material shaders the build ships, each
/// with the paths of the material shaders that author it.
#[cfg(feature = "acacia-rendering")]
fn material_pass_tags(
    store: &ProjectImportStore,
    target: &ImportTarget,
    excluded: &HashSet<AssetId>,
) -> Result<BTreeMap<MaterialPassTag, BTreeSet<String>>, BuildError> {
    let manifest = store
        .manifest(target)
        .ok_or_else(|| ContentGroupBuildError::MissingImportTarget {
            target: target.cache_key().to_owned(),
        })?;
    let mut tags = BTreeMap::<MaterialPassTag, BTreeSet<String>>::new();
    for compiled in manifest.compiled_outputs() {
        if excluded.contains(&compiled.asset_id)
            || compiled.type_name != MATERIAL_SHADER_TYPE_NAME
            || !matches!(compiled.state, CompiledOutputState::Ready { .. })
        {
            continue;
        }
        let asset_id = compiled.asset_id;
        let bytes = store
            .read_output(target, asset_id)
            .map_err(import_store_error)?
            .ok_or(ShaderBuildError::MissingCompiledShaderOutput { asset_id })?;
        let value = acacia_binary::binary_value::decode(&bytes)?;
        let shader = acacia_binary::from_value::<MaterialShader>(value)
            .map_err(|source| ShaderBuildError::DecodeCompiledMaterialShader { asset_id, source })?;
        let path = store
            .registry()
            .lookup(asset_id)
            .map_or("<unknown>", |entry| entry.key().path_without_scheme());
        for pass in shader.render.explicit_passes().into_iter().flatten() {
            tags.entry(pass.tag.clone()).or_default().insert(path.to_owned());
        }
    }
    Ok(tags)
}

/// The warnings for the material pass tags a renderer of the build skips or
/// no renderer draws, each naming the material shaders that author the tag.
#[cfg(feature = "acacia-rendering")]
pub(super) fn material_pass_tag_warnings(
    ctx: &BuildContext,
    renderers: &RendererManifest,
    shaders: &ShaderBuildOutput,
) -> Vec<String> {
    let features = super::runtime_manifest::render_features(ctx);
    let mut warnings = Vec::new();
    for (tag, paths) in &shaders.material_pass_tags {
        let materials = paths.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
        let diagnostics = acacia_render::material::material_pass_tag_diagnostics(renderers, &features, [tag]);
        warnings.extend(
            diagnostics
                .into_iter()
                .map(|diagnostic| format!("{diagnostic} (in {materials})")),
        );
    }
    warnings
}

/// acacia-build links acacia-render only with the acacia-rendering package, so
/// a build without it bakes no material shader to warn about.
#[cfg(not(feature = "acacia-rendering"))]
pub(super) fn material_pass_tag_warnings(
    _ctx: &BuildContext,
    _renderers: &acacia_loader::RendererManifest,
    _shaders: &ShaderBuildOutput,
) -> Vec<String> {
    Vec::new()
}

#[cfg(feature = "acacia-rendering")]
fn load_stage2_project_library(
    store: &ProjectImportStore,
    target: &ImportTarget,
    excluded: &HashSet<AssetId>,
    allow_compute: bool,
) -> Result<acacia_shader::ShaderLibrary, BuildError> {
    let manifest = store
        .manifest(target)
        .ok_or_else(|| ContentGroupBuildError::MissingImportTarget {
            target: target.cache_key().to_owned(),
        })?;
    let mut failures: Vec<(&str, &str, AssetId)> = Vec::new();
    for compiled in manifest.compiled_outputs() {
        if excluded.contains(&compiled.asset_id) {
            continue;
        }
        if let CompiledOutputState::Failed {
            source_path, message, ..
        } = &compiled.state
        {
            failures.push((source_path.as_str(), message.as_str(), compiled.asset_id));
        }
    }
    if !failures.is_empty() {
        failures.sort_by(|left, right| left.0.cmp(right.0).then_with(|| left.2.value().cmp(&right.2.value())));
        let failures = failures
            .into_iter()
            .map(|(path, message, asset_id)| CompiledShaderFailure {
                path: path.to_owned(),
                message: message.to_owned(),
                asset_id,
            })
            .collect();
        return Err(ShaderBuildError::CompiledOutputsFailed { failures }.into());
    }
    if !allow_compute {
        for compiled in manifest.compiled_outputs() {
            if excluded.contains(&compiled.asset_id) || compiled.type_name != SHADER_TYPE_NAME {
                continue;
            }
            if !matches!(compiled.state, CompiledOutputState::Ready { .. }) {
                continue;
            }
            let bytes = store
                .read_output(target, compiled.asset_id)
                .map_err(import_store_error)?
                .ok_or(ShaderBuildError::MissingCompiledShaderOutput {
                    asset_id: compiled.asset_id,
                })?;
            let shader = acacia_shader::engine::decode_shader(&bytes).map_err(|source| {
                ShaderBuildError::DecodeCompiledShader {
                    asset_id: compiled.asset_id,
                    source,
                }
            })?;
            if acacia_shader::engine::shader_compute(&shader).is_some() {
                let path = store
                    .registry()
                    .lookup(compiled.asset_id)
                    .map(|entry| entry.key().path_without_scheme())
                    .unwrap_or("<unknown>");
                return Err(ShaderBuildError::ComputeRequiresPackage {
                    shader: acacia_shader::engine::shader_key(&shader).shader.clone(),
                    path: path.to_owned(),
                }
                .into());
            }
        }
    }
    let bytes = store
        .read_shader_library(target)
        .map_err(import_store_error)?
        .ok_or_else(|| ShaderBuildError::MissingProjectShaderLibrary {
            target: target.cache_key().to_owned(),
        })?;
    acacia_shader::ShaderLibrary::decode(&bytes)
        .map_err(|source| ShaderBuildError::DecodeProjectShaderLibrary(source).into())
}

fn verify_build_only_project_materials(
    target: &ImportTarget,
    output_index: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
) -> Result<(), BuildError> {
    let manifest =
        output_index
            .store()
            .manifest(target)
            .ok_or_else(|| ContentGroupBuildError::MissingImportTarget {
                target: target.cache_key().to_owned(),
            })?;
    for entry in output_index.registry().all_entries() {
        if excluded.contains(&entry.id()) || !is_project_material_type(entry.type_name()) {
            continue;
        }
        let Some(raw) = manifest.output(entry.id()) else {
            continue;
        };
        if !is_project_material_type(&raw.type_name) {
            continue;
        }
        let is_matching_build_only = matches!(
            manifest.compiled_output(entry.id()),
            Some(CompiledOutput {
                type_name,
                state: CompiledOutputState::BuildOnly { input_sha256 },
                ..
            }) if type_name == &raw.type_name && input_sha256 == &raw.object_sha256
        );
        if !is_matching_build_only {
            return Err(missing_stage2_compilation_error(target));
        }
    }
    Ok(())
}

fn collect_particle_effects(
    output_index: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
) -> Result<ParticleEffects, BuildError> {
    let mut particle_effects = ParticleEffects::default();
    for entry in output_index.registry().all_entries() {
        if excluded.contains(&entry.id()) || !is_particle_effect_type_name(entry.type_name()) {
            continue;
        }
        let Some(imported) = output_index.read(entry.id())? else {
            continue;
        };
        particle_effects.decode(entry.id(), virtual_path(entry.key().as_str()), &imported)?;
    }
    Ok(particle_effects)
}

/// Canonical project-relative path for diagnostics: the asset key with its
/// `scheme://` prefix stripped (e.g. `project://assets/effects/a.acaciadata`
/// -> `assets/effects/a.acaciadata`).
fn virtual_path(key: &str) -> String {
    match key.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        None => key.to_string(),
    }
}

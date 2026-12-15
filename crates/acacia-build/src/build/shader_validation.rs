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
use std::path::PathBuf;

#[cfg(feature = "acacia-rendering")]
use acacia_asset::ProjectImportStore;
use acacia_asset::{CompiledOutput, CompiledOutputState, ImportTarget};
use acacia_core::AssetId;

use super::BuildContext;
use super::content_group_assets::{ImportOutputIndex, editor_only_asset_ids};
#[cfg(feature = "acacia-rendering")]
use super::import_lifetime::import_store_error;
use super::particle_validation::ParticleEffects;
use crate::error::BuildError as CliError;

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
pub(super) fn step_validate_engine_shaders() -> Result<(), CliError> {
    eprintln!("validating engine shader corpus...");
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let report =
        acacia_shader_aot::validate_registries(&registry.registries).map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  engine shader corpus ok: {report}");
    Ok(())
}

#[derive(Debug)]
pub(super) struct ShaderBuildOutput {
    pub(super) library_path: Option<PathBuf>,
    /// The packed particle effects, for the emitter check after packing.
    pub(super) particle_effects: ParticleEffects,
}

pub(super) fn step_build_shader_library(ctx: &BuildContext) -> Result<ShaderBuildOutput, CliError> {
    let _span = tracing::info_span!(
        target: "acacia::build",
        "step_build_shader_library",
        target = ctx.target.as_str(),
    )
    .entered();
    let target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load(&ctx.project_dir, &target)?;
    let excluded = editor_only_asset_ids(output_index.registry(), &output_index)?;
    let particle_effects = collect_particle_effects(&output_index, &excluded)?;

    // acacia-build links the shader compiler only with the acacia-rendering
    // package; a project that enables it fails on a build without it.
    #[cfg(feature = "acacia-rendering")]
    if !ctx.is_server() && ctx.engine_packages.contains("acacia-rendering") {
        return bake_shader_library(ctx, &target, &output_index, &excluded, particle_effects);
    }

    #[cfg(feature = "acacia-rendering")]
    if ctx.engine_packages.contains("acacia-rendering") {
        let allow_compute = ctx.engine_packages.contains("acacia-compute");
        let inputs = acacia_import::collect_project_material_inputs(output_index.store(), &target, &[], allow_compute)
            .map_err(import_store_error)?;
        if !inputs.manifest_up_to_date {
            return Err(missing_stage2_compilation_error(&target));
        }
    }

    verify_build_only_project_materials(&target, &output_index, &excluded)?;
    Ok(ShaderBuildOutput {
        library_path: None,
        particle_effects,
    })
}

fn missing_stage2_compilation_error(target: &ImportTarget) -> CliError {
    CliError::Other(format!(
        "import target '{}' has no matching Stage 2 shader and material compilation; \
         import the project for '{}' before building",
        target.cache_key(),
        target.cache_key(),
    ))
}

#[cfg(feature = "acacia-rendering")]
fn bake_shader_library(
    ctx: &BuildContext,
    target: &ImportTarget,
    output_index: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
    particle_effects: ParticleEffects,
) -> Result<ShaderBuildOutput, CliError> {
    // A tool links wgpu next to the native backend and picks one when it
    // starts, so its library carries an artifact for each.
    let backends = ctx.target.linked_graphics_backends(ctx.manifest.project.kind);
    let allow_compute = ctx.engine_packages.contains("acacia-compute");
    let inputs = acacia_import::collect_project_material_inputs(output_index.store(), target, &backends, allow_compute)
        .map_err(import_store_error)?;
    if !inputs.manifest_up_to_date {
        return Err(missing_stage2_compilation_error(target));
    }

    let project_library = if inputs.is_empty() {
        acacia_shader::ShaderLibrary::new()
    } else {
        let library = load_stage2_project_library(output_index.store(), target, excluded, allow_compute)?;
        eprintln!(
            "  project shaders: reused Stage 2 shader library ({} variants)",
            library.len()
        );
        library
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
    .map_err(CliError::from)?;
    library
        .merge_from(&project_library)
        .map_err(|error| CliError::Other(error.to_string()))?;

    let variant_count = library.len();
    let encoded = library.encode().map_err(|error| CliError::Other(error.to_string()))?;
    std::fs::create_dir_all(&ctx.build_dir)?;
    let path = ctx.build_dir.join("shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(encoded.as_slice()) {
        std::fs::write(&path, &encoded)?;
    }
    eprintln!("  baked {variant_count} shader variants into {} bytes", encoded.len());
    Ok(ShaderBuildOutput {
        library_path: Some(path),
        particle_effects,
    })
}

#[cfg(feature = "acacia-rendering")]
fn load_stage2_project_library(
    store: &ProjectImportStore,
    target: &ImportTarget,
    excluded: &HashSet<AssetId>,
    allow_compute: bool,
) -> Result<acacia_shader::ShaderLibrary, CliError> {
    let manifest = store.manifest(target).ok_or_else(|| {
        CliError::Other(format!(
            "failed to load import target '{}': missing",
            target.cache_key()
        ))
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
        return Err(CliError::Other(format_compiled_failures(&failures)));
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
                .ok_or_else(|| {
                    CliError::Other(format!(
                        "compiled shader output {} is missing from import store",
                        compiled.asset_id
                    ))
                })?;
            let shader = acacia_shader::Shader::decode(&bytes).map_err(|error| {
                CliError::Other(format!(
                    "compiled shader output {} failed to decode: {error}",
                    compiled.asset_id
                ))
            })?;
            if shader.compute().is_some() {
                let path = store
                    .registry()
                    .lookup(compiled.asset_id)
                    .map(|entry| entry.key().path_without_scheme())
                    .unwrap_or("<unknown>");
                return Err(CliError::Other(format!(
                    "project shader '{}' ('{path}') contains compute entry points \
                     but the project does not enable the 'acacia-compute' engine package",
                    shader.key().shader
                )));
            }
        }
    }
    let bytes = store
        .read_shader_library(target)
        .map_err(import_store_error)?
        .ok_or_else(|| {
            CliError::Other(format!(
                "import target '{}' has no compiled project shader library",
                target.cache_key()
            ))
        })?;
    acacia_shader::ShaderLibrary::decode(&bytes)
        .map_err(|error| CliError::Other(format!("failed to decode compiled project shader library: {error}")))
}

#[cfg(feature = "acacia-rendering")]
fn format_compiled_failures(failures: &[(&str, &str, AssetId)]) -> String {
    if failures.len() == 1 {
        let (source_path, message, _) = failures[0];
        if message.contains(source_path) {
            return format!("shader library build failed: {message}");
        }
        return format!("shader library build failed: {source_path}: {message}");
    }
    let mut output = format!(
        "project shader and material compilation failed ({} errors):",
        failures.len()
    );
    for &(source_path, message, _) in failures {
        use std::fmt::Write as _;
        if message.contains(source_path) {
            let _ = write!(&mut output, "\n  - {message}");
        } else {
            let _ = write!(&mut output, "\n  - {source_path}: {message}");
        }
    }
    output
}

fn verify_build_only_project_materials(
    target: &ImportTarget,
    output_index: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
) -> Result<(), CliError> {
    let manifest = output_index.store().manifest(target).ok_or_else(|| {
        CliError::Other(format!(
            "failed to load import target '{}': missing",
            target.cache_key()
        ))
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
) -> Result<ParticleEffects, CliError> {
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

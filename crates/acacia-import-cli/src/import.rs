//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::{
    path::{Component, Path},
    sync::{Arc, atomic::AtomicBool},
};

use acacia_asset::{ImportRole, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_import::{
    ImportBatchCancellation, ImportBatchCompletion, ImportOptions, ImportPreparationControl, ImportReport,
    ProjectImportService, RegistryValidationMode,
};
use acacia_project::manifest::ImportCacheRetry;

use crate::error::ImportCliError;

/// Import every asset under `<project>/assets/` for the exact target platform,
/// print what it came to on stderr and return structured timing and cache
/// telemetry in an [`ImportReport`].
///
/// An import writes the machine-local store alone. `publish_baseline` copies
/// the generation it commits into the tracked `<project>/imports/` baseline,
/// which is the only way a new asset-id map reaches a collaborator.
///
/// `cache_retry` says whether a failed step that read an import cache entry
/// clears it and imports its source again; `None` reads `[assets]
/// import_cache_retry` from the project manifest. The import stops once
/// `canceled` is set.
pub fn cmd_import_report(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    publish_baseline: bool,
    cache_retry: Option<ImportCacheRetry>,
    canceled: &Arc<AtomicBool>,
) -> Result<ImportReport, ImportCliError> {
    let _span = tracing::info_span!(
        target: "acacia::import_cli",
        "cmd_import",
        target = target_platform,
        publish_baseline,
    )
    .entered();
    let import_service = open_service(project, target_platform, role, cache_retry, canceled)?;
    let (_, report) = import_service.import_all_report()?;
    for retried in &report.retried {
        eprintln!(
            "cleared the import cache of {} and imported it again from source after: {}",
            retried.source_path, retried.first_attempt
        );
    }
    for diagnostic in &report.compiled_diagnostics {
        eprintln!(
            "project shader/material compile error ({}): {}",
            diagnostic.source_path, diagnostic.message
        );
    }
    if publish_baseline {
        cmd_publish_baseline(project)?;
    }
    eprintln!(
        "imported {} assets ({} target)",
        report.executed_count + report.skipped_count,
        target_platform
    );
    if report.project_materials.compiled {
        let stats = &report.project_materials;
        eprintln!(
            "compiled project shaders/materials: shader_backends={} (cache_hits={}), \
             material_shaders={} (cache_hits={}), material_instances={} (cache_hits={})",
            stats.shader_backend_compiles,
            stats.shader_backend_cache_hits,
            stats.material_shader_compiles,
            stats.material_shader_cache_hits,
            stats.material_instance_compiles,
            stats.material_instance_cache_hits,
        );
    }
    Ok(report)
}

/// Import the assets at `paths`, project-relative paths under `assets/` where a
/// subasset's path (`file#name`) imports the file it comes from, from scratch
/// when `force` holds. Answers the asset of each path, in order.
pub fn cmd_import_paths(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    paths: &[String],
    force: bool,
    cache_retry: Option<ImportCacheRetry>,
    canceled: &Arc<AtomicBool>,
) -> Result<Vec<AssetId>, ImportCliError> {
    let sources = asset_sources(paths)?;
    let import_service = open_service(project, target_platform, role, cache_retry, canceled)?;
    import_sources(&import_service, &sources, force, canceled)
}

/// The file each of `paths` comes from, which lies under `assets/`.
fn asset_sources(paths: &[String]) -> Result<Vec<String>, ImportCliError> {
    paths
        .iter()
        .map(|path| {
            let source = path.split('#').next().unwrap_or(path);
            let inside_assets = source.strip_prefix("assets/").is_some_and(|rest| {
                !rest.is_empty()
                    && Path::new(rest)
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
            });
            if inside_assets {
                Ok(source.to_owned())
            } else {
                Err(ImportCliError::AssetPathOutsideAssets { path: path.clone() })
            }
        })
        .collect()
}

fn import_sources(
    import_service: &ProjectImportService,
    sources: &[String],
    force: bool,
    canceled: &Arc<AtomicBool>,
) -> Result<Vec<AssetId>, ImportCliError> {
    let files = sources
        .iter()
        .map(|source| import_service.project_root().join(source))
        .collect::<Vec<_>>();
    let cancellation = ImportBatchCancellation::from_flag(Arc::clone(canceled));
    let completion =
        import_service.import_files_with_progress(&files, ImportOptions { force }, &cancellation, |_| {})?;
    let ImportBatchCompletion::Published { generation_sha256, .. } = completion else {
        return Err(ImportCliError::Canceled);
    };
    let store = ProjectImportStore::open_generation(import_service.project_root(), &generation_sha256)?;
    sources
        .iter()
        .map(|source| {
            store
                .registry()
                .lookup_by_path(source)
                .map(|entry| entry.id())
                .ok_or_else(|| ImportCliError::AssetNotImported { path: source.clone() })
        })
        .collect()
}

fn open_service(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    cache_retry: Option<ImportCacheRetry>,
    canceled: &Arc<AtomicBool>,
) -> Result<ProjectImportService, ImportCliError> {
    if !project.join("assets").exists() {
        return Err(ImportCliError::MissingAssetsDirectory {
            project: project.to_path_buf(),
        });
    }
    let target = ImportTarget::for_role(target_platform, role)?;
    Ok(ProjectImportService::open_with_registry_validation_mode(
        project,
        role.runtime_role(),
        &target,
        RegistryValidationMode::Strict,
        preparation_control(cache_retry, canceled),
    )?)
}

/// Copy the generation the project's last import committed into its tracked
/// `imports/` baseline, which is how a new asset-id map reaches a collaborator.
pub fn cmd_publish_baseline(project: &Path) -> Result<(), ImportCliError> {
    let published = ProjectImportStore::publish_baseline(project)?;
    eprintln!(
        "published generation {} to {}",
        published.generation_sha256(),
        published.baseline_root().display()
    );
    Ok(())
}

/// The preparation an import runs with: `cache_retry` when the command names
/// one, else `None`, so the service reads `[assets] import_cache_retry` from
/// the project manifest. The import ends once `canceled` is set.
fn preparation_control(cache_retry: Option<ImportCacheRetry>, canceled: &Arc<AtomicBool>) -> ImportPreparationControl {
    ImportPreparationControl {
        cache_retry,
        canceled: Arc::clone(canceled),
        ..ImportPreparationControl::default()
    }
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import/mod.rs"]
mod tests;

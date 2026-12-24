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
    ImportBatchCancellation, ImportBatchCompletion, ImportOptions, ImportReport, ProjectImportService,
};

use crate::error::ImportCliError;

/// Import every asset under `<project>/assets/` for the exact target platform,
/// print what it came to on stderr and return structured timing and cache
/// telemetry in an [`ImportReport`].
///
/// An import writes the machine-local store alone. `publish_baseline` copies
/// the generation it commits into the tracked `<project>/imports/` baseline,
/// which is the only way a new asset-id map reaches a collaborator.
///
/// The import runs through the service `open` opens for the project and its
/// target, which hosts the importers the project's assets bind; `open` runs
/// once the project is known to have an `assets/` folder.
pub fn cmd_import_report<E: From<ImportCliError>>(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    publish_baseline: bool,
    open: impl FnOnce(&Path, &ImportTarget) -> Result<ProjectImportService, E>,
) -> Result<ImportReport, E> {
    let _span = tracing::info_span!(
        target: "acacia::import_cli",
        "cmd_import",
        target = target_platform,
        publish_baseline,
    )
    .entered();
    let import_service = open_service(project, target_platform, role, open)?;
    Ok(import_all(project, target_platform, &import_service, publish_baseline)?)
}

/// Import every asset through `import_service`, then publish the baseline when
/// `publish_baseline` holds.
fn import_all(
    project: &Path,
    target_platform: &str,
    import_service: &ProjectImportService,
    publish_baseline: bool,
) -> Result<ImportReport, ImportCliError> {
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
///
/// The import runs through the service `open` opens, as for
/// [`cmd_import_report`], once every path lies under `assets/`, and stops once
/// `canceled` is set.
pub fn cmd_import_paths<E: From<ImportCliError>>(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    paths: &[String],
    force: bool,
    canceled: &Arc<AtomicBool>,
    open: impl FnOnce(&Path, &ImportTarget) -> Result<ProjectImportService, E>,
) -> Result<Vec<AssetId>, E> {
    let sources = asset_sources(paths)?;
    let import_service = open_service(project, target_platform, role, open)?;
    Ok(import_sources(&import_service, &sources, force, canceled)?)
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

/// The service `open` opens for the project's import of `target_platform` in
/// `role`, once the project is known to have an `assets/` folder.
fn open_service<E: From<ImportCliError>>(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    open: impl FnOnce(&Path, &ImportTarget) -> Result<ProjectImportService, E>,
) -> Result<ProjectImportService, E> {
    if !project.join("assets").exists() {
        return Err(ImportCliError::MissingAssetsDirectory {
            project: project.to_path_buf(),
        }
        .into());
    }
    let target = ImportTarget::for_role(target_platform, role).map_err(ImportCliError::from)?;
    open(project, &target)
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

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import/mod.rs"]
mod tests;

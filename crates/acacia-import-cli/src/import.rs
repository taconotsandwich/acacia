//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{ImportRole, ImportTarget, ProjectImportStore};
use acacia_import::{
    HostPluginRole, ImportPreparationControl, ImportReport, ProjectImportService, RegistryValidationMode,
};
use acacia_project::manifest::ImportCacheRetry;

use crate::error::ImportCliError;

/// Import every asset under `<project>/assets/` for the exact target platform.
///
/// An import writes the machine-local store alone. `publish_baseline` copies
/// the generation it commits into the tracked `<project>/imports/` baseline,
/// which is the only way a new asset-id map reaches a collaborator.
pub fn cmd_import(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    publish_baseline: bool,
    cache_retry: Option<ImportCacheRetry>,
) -> Result<(), ImportCliError> {
    let report = cmd_import_report(project, target_platform, role, publish_baseline, cache_retry)?;
    eprintln!(
        "imported {} assets ({} target)",
        report.executed_count + report.skipped_count,
        target_platform
    );
    if report.project_materials.compiled {
        let stats = report.project_materials;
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
    Ok(())
}

/// Import every asset under `<project>/assets/` and return structured timing and
/// cache telemetry in an [`ImportReport`].
///
/// `cache_retry` says whether a failed step that read an import cache entry
/// clears it and imports its source again; `None` reads `[assets]
/// import_cache_retry` from the project manifest.
pub fn cmd_import_report(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    publish_baseline: bool,
    cache_retry: Option<ImportCacheRetry>,
) -> Result<ImportReport, ImportCliError> {
    let _span = tracing::info_span!(
        target: "acacia::import_cli",
        "cmd_import",
        target = target_platform,
        publish_baseline,
    )
    .entered();
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(ImportCliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let target =
        ImportTarget::for_role(target_platform, role).map_err(|error| ImportCliError::Other(error.to_string()))?;
    let import_service = ProjectImportService::open_with_registry_validation_mode(
        project,
        host_plugin_role(role),
        &target,
        RegistryValidationMode::Strict,
        preparation_control(cache_retry),
    )?;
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
        let published = ProjectImportStore::publish_baseline(project)?;
        eprintln!(
            "published generation {} to {}",
            published.generation_sha256(),
            published.baseline_root().display()
        );
    }
    Ok(report)
}

/// The preparation an import runs with: `cache_retry` when the command names
/// one, else `None`, so the service reads `[assets] import_cache_retry` from
/// the project manifest.
fn preparation_control(cache_retry: Option<ImportCacheRetry>) -> ImportPreparationControl {
    ImportPreparationControl {
        cache_retry,
        ..ImportPreparationControl::default()
    }
}

fn host_plugin_role(role: ImportRole) -> HostPluginRole {
    match role {
        ImportRole::Editor | ImportRole::Client => HostPluginRole::Client,
        ImportRole::Server => HostPluginRole::Server,
    }
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import/mod.rs"]
mod tests;

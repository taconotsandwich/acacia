//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{ImportRole, ImportTarget, ProjectImportStore};
use acacia_import::{HostPluginRole, ImportReport, ProjectImportService};

use crate::error::ImportCliError as CliError;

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
) -> Result<(), CliError> {
    let report = cmd_import_report(project, target_platform, role, publish_baseline)?;
    eprintln!(
        "imported {} assets ({} target)",
        report.executed_count + report.skipped_count,
        target_platform
    );
    Ok(())
}

/// Import every asset under `<project>/assets/` and return structured timing and
/// cache telemetry in an [`ImportReport`].
pub fn cmd_import_report(
    project: &Path,
    target_platform: &str,
    role: ImportRole,
    publish_baseline: bool,
) -> Result<ImportReport, CliError> {
    let _span = tracing::info_span!(
        target: "acacia::import_cli",
        "cmd_import",
        target = target_platform,
        publish_baseline,
    )
    .entered();
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(CliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let target = ImportTarget::for_role(target_platform, role).map_err(|error| CliError::Other(error.to_string()))?;
    let import_service = ProjectImportService::open(project, host_plugin_role(role), &target)?;
    let (_, report) = import_service.import_all_report()?;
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

fn host_plugin_role(role: ImportRole) -> HostPluginRole {
    match role {
        ImportRole::Editor | ImportRole::Client => HostPluginRole::Client,
        ImportRole::Server => HostPluginRole::Server,
    }
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import/mod.rs"]
mod tests;

//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{ImportRole, ImportTarget, ProjectImportStore};
use acacia_import::{HostPluginRole, ProjectImportService};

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
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(CliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let target = ImportTarget::for_role(target_platform, role)
        .map_err(|error| CliError::Other(error.to_string()))?;
    let import_service = ProjectImportService::open(project, host_plugin_role(role), &target)?;
    let imported = import_project(&import_service)?;
    eprintln!("imported {} assets ({} target)", imported, target_platform);
    if publish_baseline {
        let published = ProjectImportStore::publish_baseline(project)?;
        eprintln!(
            "published generation {} to {}",
            published.generation_sha256(),
            published.baseline_root().display()
        );
    }
    Ok(())
}

fn host_plugin_role(role: ImportRole) -> HostPluginRole {
    match role {
        ImportRole::Editor | ImportRole::Client => HostPluginRole::Client,
        ImportRole::Server => HostPluginRole::Server,
    }
}

fn import_project(import_service: &ProjectImportService) -> Result<usize, CliError> {
    Ok(import_service.import_all()?.len())
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/import/mod.rs"]
mod tests;

//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{project_import_cache_dir, ImportRole, ImportTarget};
use acacia_import::{project_importer_registry, HostPluginRole};
use acacia_project::manifest::ProjectManifest;

use crate::error::ImportCliError as CliError;

/// Import every asset under `<project>/assets/` for the exact target platform.
pub fn cmd_import(project: &Path, target_platform: &str) -> Result<(), CliError> {
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(CliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let cache_dir = project_import_cache_dir(project);
    std::fs::create_dir_all(&cache_dir)?;

    let target = ImportTarget::standard(target_platform, ImportRole::Client)
        .map_err(|error| CliError::Other(error.to_string()))?;
    let manifest = ProjectManifest::load(project)?;
    let engine_packages = manifest.resolve_engine_packages()?;
    // The exact target selects the platform's texture format and size limit.
    let mut pipeline =
        project_importer_registry(project, &manifest, HostPluginRole::Client, |package| {
            engine_packages.contains(package)
        })
        .map_err(|error| CliError::Other(error.to_string()))?
        .into_pipeline_with_target(&asset_dir, &cache_dir, target);
    pipeline.load_state()?;
    let imported = pipeline.import_all()?;
    pipeline.save_state()?;
    eprintln!(
        "imported {} assets ({} target)",
        imported.len(),
        target_platform
    );
    Ok(())
}

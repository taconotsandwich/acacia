//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{project_import_cache_dir, PlatformProfile};
use acacia_import::{project_importer_registry, HostPluginRole};
use acacia_project::manifest::ProjectManifest;

use crate::error::ImportCliError as CliError;

/// Import every asset under `<project>/assets/` for the given platform
/// profile name. Writes per-profile cache files and persists the registry +
/// manifest.
pub fn cmd_import(project: &Path, profile_name: &str) -> Result<(), CliError> {
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(CliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let cache_dir = project_import_cache_dir(project);
    std::fs::create_dir_all(&cache_dir)?;

    let profile = PlatformProfile {
        name: profile_name.to_string(),
        ..PlatformProfile::default()
    };
    let manifest = ProjectManifest::load(project)?;
    let engine_packages = manifest.resolve_engine_packages()?;
    // Apply texture-format default from the profile name so the CLI selects
    // a sensible compressor (BC for desktop, ASTC for mobile, ETC2 for web).
    let mut pipeline = project_importer_registry(
        project,
        &manifest,
        profile.clone(),
        HostPluginRole::Client,
        |package| engine_packages.contains(package),
    )
    .map_err(|error| CliError::Other(error.to_string()))?
    .into_pipeline_with_profile(&asset_dir, &cache_dir, profile);
    pipeline.load_state()?;
    let imported = pipeline.import_all()?;
    pipeline.save_state()?;
    eprintln!(
        "imported {} assets ({} profile)",
        imported.len(),
        profile_name
    );
    Ok(())
}

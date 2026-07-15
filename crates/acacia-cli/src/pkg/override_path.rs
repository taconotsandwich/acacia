use std::path::Path;

use acacia_pkg::local_overrides::LocalOverrides;

use crate::error::CliError;

pub fn cmd_pkg_override_path(project_dir: &Path, create: bool) -> Result<(), CliError> {
    acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let project_dir = std::fs::canonicalize(project_dir)?;
    let path = if create {
        LocalOverrides::ensure_file(&project_dir)
    } else {
        LocalOverrides::file_path(&project_dir)
    }
    .map_err(|error| CliError::Other(error.to_string()))?;
    println!("{}", path.display());
    Ok(())
}

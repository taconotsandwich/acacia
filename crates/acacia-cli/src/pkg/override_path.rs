use std::path::{Path, PathBuf};

use acacia_pkg::local_overrides::LocalOverrides;

use crate::error::CliError;

/// The machine-local override file of a project, made when `create` says so.
pub(super) fn override_path(project_dir: &Path, create: bool) -> Result<PathBuf, CliError> {
    acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let project_dir = std::fs::canonicalize(project_dir)?;
    Ok(if create {
        LocalOverrides::ensure_file(&project_dir)
    } else {
        LocalOverrides::file_path(&project_dir)
    }?)
}

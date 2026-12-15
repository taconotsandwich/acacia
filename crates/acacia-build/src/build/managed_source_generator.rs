use std::path::{Path, PathBuf};

use super::BuildError;

pub(super) fn msbuild_absolute_path(path: &Path) -> Result<PathBuf, BuildError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|source| crate::error::ManagedBuildError::ResolveMsBuildCurrentDir {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(cwd.join(path))
}

use std::path::{Path, PathBuf};

use super::CliError;

pub(super) fn msbuild_absolute_path(path: &Path) -> Result<PathBuf, CliError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|err| {
        CliError::Other(format!(
            "failed to resolve current directory for MSBuild path {}: {err}",
            path.display()
        ))
    })?;
    Ok(cwd.join(path))
}

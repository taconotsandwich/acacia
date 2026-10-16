use acacia_paths::install::InstallLayout;
use std::path::{Path, PathBuf};

pub fn startup_project_path_from(
    args: impl IntoIterator<Item = std::ffi::OsString>,
    env_project: Option<std::ffi::OsString>,
    default: impl FnOnce() -> PathBuf,
) -> PathBuf {
    positional_project_arg(args)
        .map(PathBuf::from)
        .or_else(|| env_project.map(PathBuf::from))
        .unwrap_or_else(default)
}

fn positional_project_arg(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    let mut after_separator = false;
    for arg in args {
        if after_separator {
            return Some(arg);
        }
        if arg == "--" {
            after_separator = true;
            continue;
        }
        if arg.to_string_lossy().starts_with('-') {
            continue;
        }
        return Some(arg);
    }
    None
}

/// The sample an installed editor opens when given no project; an editor run
/// out of cargo output opens the workspace's copy.
pub fn resolve_default_project_path_from_executable(
    current_exe: Option<&Path>,
    workspace_default: &Path,
) -> PathBuf {
    current_exe
        .and_then(packaged_default_project_path)
        .unwrap_or_else(|| workspace_default.to_path_buf())
}

fn packaged_default_project_path(current_exe: &Path) -> Option<PathBuf> {
    let layout = InstallLayout::of_executable(current_exe)?;
    Some(
        layout
            .bundle()?
            .resources_dir()
            .join("samples/sample-3d-minimal"),
    )
}

#[cfg(test)]
#[path = "../tests/startup_paths.rs"]
mod tests;

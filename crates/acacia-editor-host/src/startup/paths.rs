use acacia_paths::bundle::bundled_macos_contents_dir_from_executable;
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

pub fn resolve_default_project_path_from_executable(
    current_exe: Option<&Path>,
    workspace_default: &Path,
) -> PathBuf {
    let canonical_exe = current_exe.and_then(|executable| executable.canonicalize().ok());
    resolve_default_project_path(
        current_exe,
        canonical_exe.as_deref(),
        workspace_default,
        |candidate| candidate.is_dir(),
    )
}

fn resolve_default_project_path(
    current_exe: Option<&Path>,
    canonical_exe: Option<&Path>,
    workspace_default: &Path,
    candidate_exists: impl Fn(&Path) -> bool,
) -> PathBuf {
    let direct_candidate = current_exe.and_then(packaged_default_project_path);
    let canonical_candidate = canonical_exe.and_then(packaged_default_project_path);

    if let Some(candidate) = direct_candidate
        .as_deref()
        .filter(|candidate| candidate_exists(candidate))
    {
        return candidate.to_path_buf();
    }
    if let Some(candidate) = canonical_candidate
        .as_deref()
        .filter(|candidate| candidate_exists(candidate))
    {
        return candidate.to_path_buf();
    }

    canonical_candidate
        .or(direct_candidate)
        .unwrap_or_else(|| workspace_default.to_path_buf())
}

fn packaged_default_project_path(current_exe: &Path) -> Option<PathBuf> {
    let executable_dir = current_exe.parent()?;

    if let Some(contents_dir) = bundled_macos_contents_dir_from_executable(current_exe) {
        return Some(contents_dir.join("Resources/samples/sample-3d-minimal"));
    }

    if executable_dir.file_name() == Some(std::ffi::OsStr::new("bin")) {
        return Some(
            executable_dir
                .parent()?
                .join("resources/samples/sample-3d-minimal"),
        );
    }

    None
}

#[cfg(test)]
#[path = "../tests/startup_paths.rs"]
mod tests;

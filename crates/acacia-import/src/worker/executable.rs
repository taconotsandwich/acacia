use std::path::{Path, PathBuf};

use acacia_paths::bundle::outer_macos_contents_dir_from_helper_executable;

pub(crate) const WORKER_SESSION_TOKEN_ENV: &str = "ACACIA_IMPORT_WORKER_SESSION_TOKEN";

#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkerExecutableError {
    #[error("import worker path `{path}` is not absolute")]
    NotAbsolute { path: PathBuf },
    #[error("failed to locate the running Acacia host executable: {0}")]
    CurrentExecutable(std::io::Error),
    #[error("Acacia host executable `{path}` has no parent directory")]
    MissingHostDirectory { path: PathBuf },
    #[error("import worker was not found in any searched location: {0}")]
    NotFound(String),
    #[error("failed to resolve import worker `{path}`: {error}")]
    Resolve {
        path: PathBuf,
        error: std::io::Error,
    },
    #[error("import worker `{path}` is not a regular file")]
    NotFile { path: PathBuf },
    #[cfg(unix)]
    #[error("import worker `{path}` is not executable")]
    NotExecutable { path: PathBuf },
}

pub(crate) fn resolve_worker_executable() -> Result<PathBuf, WorkerExecutableError> {
    let host = std::env::current_exe().map_err(WorkerExecutableError::CurrentExecutable)?;
    resolve_worker_executable_for(&host)
}

fn resolve_worker_executable_for(host_executable: &Path) -> Result<PathBuf, WorkerExecutableError> {
    // The host can be launched through a symlink -- an installed bundle links one
    // command into `bin` and keeps the worker beside the real executable -- so the
    // resolved path is searched alongside the launch path. Resolving is best effort:
    // when it fails only the candidates it would have contributed are lost.
    let resolved_host = host_executable.canonicalize().ok();
    let hosts: Vec<&Path> = std::iter::once(host_executable)
        .chain(resolved_host.as_deref())
        .collect();

    let mut candidates = Vec::new();
    for host in &hosts {
        if let Some(directory) = host.parent() {
            push_worker_candidate(&mut candidates, directory);
        }
    }
    // A packaged editor is the main executable of a nested helper app while the worker
    // is staged in the outer bundle, so no sibling of the host holds it. Both host
    // paths are inspected because a dev bundle only shows that shape on the launch
    // path: the editor there is a symlink whose target lives outside the bundle.
    for host in &hosts {
        if let Some(contents) = outer_macos_contents_dir_from_helper_executable(host) {
            push_worker_candidate(&mut candidates, &contents.join("MacOS"));
        }
    }

    if candidates.is_empty() {
        return Err(WorkerExecutableError::MissingHostDirectory {
            path: host_executable.to_path_buf(),
        });
    }

    for candidate in &candidates {
        if let Ok(worker) = validate_worker_executable(candidate.clone()) {
            return Ok(worker);
        }
    }

    Err(WorkerExecutableError::NotFound(
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
    ))
}

// The launch path and the resolved path are usually the same file, so a candidate is
// recorded once and a failure never names the same place twice.
fn push_worker_candidate(candidates: &mut Vec<PathBuf>, directory: &Path) {
    let candidate = directory.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    if !candidates.contains(&candidate) {
        candidates.push(candidate);
    }
}

pub(crate) fn validate_worker_executable(
    candidate: PathBuf,
) -> Result<PathBuf, WorkerExecutableError> {
    if !candidate.is_absolute() {
        return Err(WorkerExecutableError::NotAbsolute { path: candidate });
    }
    let resolved = candidate
        .canonicalize()
        .map_err(|error| WorkerExecutableError::Resolve {
            path: candidate,
            error,
        })?;
    let metadata = resolved
        .metadata()
        .map_err(|error| WorkerExecutableError::Resolve {
            path: resolved.clone(),
            error,
        })?;
    if !metadata.is_file() {
        return Err(WorkerExecutableError::NotFile { path: resolved });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(WorkerExecutableError::NotExecutable { path: resolved });
        }
    }
    Ok(resolved)
}

#[cfg(test)]
#[path = "../tests/worker/executable/mod.rs"]
mod tests;

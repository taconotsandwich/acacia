use std::path::{Path, PathBuf};

pub(crate) const WORKER_SESSION_TOKEN_ENV: &str = "ACACIA_IMPORT_WORKER_SESSION_TOKEN";

#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkerExecutableError {
    #[error("import worker path `{path}` is not absolute")]
    NotAbsolute { path: PathBuf },
    #[error("failed to locate the running Acacia host executable: {0}")]
    CurrentExecutable(std::io::Error),
    #[error("Acacia host executable `{path}` has no parent directory")]
    MissingHostDirectory { path: PathBuf },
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
    // sibling lookup starts from the resolved path, not from the launch path.
    let host_executable = host_executable
        .canonicalize()
        .map_err(WorkerExecutableError::CurrentExecutable)?;
    let directory =
        host_executable
            .parent()
            .ok_or_else(|| WorkerExecutableError::MissingHostDirectory {
                path: host_executable.clone(),
            })?;
    validate_worker_executable(directory.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    )))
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
mod tests {
    use super::*;

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn executable(path: &Path) {
        std::fs::write(path, b"worker").unwrap();
        #[cfg(unix)]
        {
            let mut permissions = path.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(path, permissions).unwrap();
        }
    }

    #[test]
    fn resolves_only_the_exact_sibling() {
        let directory = tempfile::tempdir().unwrap();
        let host = directory.path().join("acacia");
        executable(&host);
        let worker = directory.path().join(format!(
            "acacia-import-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        executable(&worker);

        assert_eq!(
            resolve_worker_executable_for(&host).unwrap(),
            worker.canonicalize().unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolves_through_a_symlinked_host() {
        let installed = tempfile::tempdir().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let host = directory.path().join("acacia");
        executable(&host);
        let worker = directory.path().join(format!(
            "acacia-import-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        executable(&worker);
        let link = installed.path().join("acacia");
        std::os::unix::fs::symlink(&host, &link).unwrap();

        assert_eq!(
            resolve_worker_executable_for(&link).unwrap(),
            worker.canonicalize().unwrap()
        );
    }

    #[test]
    fn missing_sibling_is_a_hard_error() {
        let directory = tempfile::tempdir().unwrap();
        let host = directory.path().join("acacia");
        executable(&host);

        assert!(matches!(
            resolve_worker_executable_for(&host),
            Err(WorkerExecutableError::Resolve { .. })
        ));
    }
}

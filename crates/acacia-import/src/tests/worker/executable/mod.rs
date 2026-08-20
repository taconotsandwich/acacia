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

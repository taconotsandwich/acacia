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

/// The outer bundle staged next to a nested helper app, the shape a packaged
/// editor runs from.
fn outer_bundle_with_worker(root: &Path) -> (PathBuf, PathBuf) {
    outer_bundle_named(root, "Outer.app")
}

// A built bundle is staged as `acacia.app`; installing one copies that tree to
// `dev-bundles/<id>/payload`, so the outer directory carries no `.app`
// extension. Both roots hold the same `Contents/Library/Helpers` shape.
fn outer_bundle_named(root: &Path, outer_dir: &str) -> (PathBuf, PathBuf) {
    let outer_resources = root.join(outer_dir).join("Contents").join("Resources");
    std::fs::create_dir_all(&outer_resources).unwrap();
    std::fs::write(
        outer_resources.join(acacia_paths::install::INSTALL_IDENTITY_FILE),
        b"{}",
    )
    .unwrap();
    let outer_macos = root.join(outer_dir).join("Contents").join("MacOS");
    std::fs::create_dir_all(&outer_macos).unwrap();
    let worker = outer_macos.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    executable(&worker);
    let helper_macos = root
        .join(outer_dir)
        .join("Contents")
        .join("Library")
        .join("Helpers")
        .join("Acacia Editor.app")
        .join("Contents")
        .join("MacOS");
    std::fs::create_dir_all(&helper_macos).unwrap();

    (worker, helper_macos.join("acacia-editor"))
}

#[test]
fn resolves_the_worker_staged_in_the_outer_bundle() {
    let root = tempfile::tempdir().unwrap();
    let (worker, host) = outer_bundle_with_worker(root.path());
    executable(&host);

    assert_eq!(
        resolve_worker_executable_for(&host).unwrap(),
        worker.canonicalize().unwrap()
    );
}

#[test]
fn resolves_the_worker_staged_in_an_installed_bundle() {
    let root = tempfile::tempdir().unwrap();
    let (worker, host) = outer_bundle_named(root.path(), "payload");
    executable(&host);

    assert_eq!(
        resolve_worker_executable_for(&host).unwrap(),
        worker.canonicalize().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn resolves_the_outer_bundle_worker_through_a_symlinked_host() {
    let root = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir().unwrap();
    let (worker, host) = outer_bundle_with_worker(root.path());
    let built = build.path().join("acacia-editor");
    executable(&built);
    std::os::unix::fs::symlink(&built, &host).unwrap();

    assert_eq!(
        resolve_worker_executable_for(&host).unwrap(),
        worker.canonicalize().unwrap()
    );
}

#[test]
fn missing_sibling_is_a_hard_error() {
    let directory = tempfile::tempdir().unwrap();
    let host = directory.path().join("acacia");
    executable(&host);

    let error = resolve_worker_executable_for(&host).unwrap_err();
    let message = error.to_string();

    assert!(matches!(error, WorkerExecutableError::NotFound(_)));
    let sibling = directory.path().join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    assert!(
        message.contains(&sibling.display().to_string()),
        "{message}"
    );
}

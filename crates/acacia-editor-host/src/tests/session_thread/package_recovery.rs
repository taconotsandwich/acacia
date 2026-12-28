use std::fs;

use acacia_asset::ProjectImportStore;

use super::*;

#[test]
fn package_requests_recover_interrupted_refreshes_on_the_session_thread() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let (session, _) = EditorSession::create_project(&project, None).unwrap();
    let thread = SessionThread::spawn(move || session).unwrap();
    let handle = thread.handle();
    let request = EditorHostRequest::new(api::PROJECT_ENGINE_PACKAGES_LIST);
    let before = handle.dispatch(request.clone());
    assert!(before.error.is_none(), "initial packages: {before:?}");

    let manifest = project.join("project.acaprj");
    let original = fs::read(&manifest).unwrap();
    let mut candidate = original.clone();
    candidate.extend_from_slice(b"\n\n");
    let journal = project.join("caches/builds/package-refresh");
    let mut fence = ProjectImportStore::acquire_write_fence(&project).unwrap();
    let head = fence
        .open()
        .unwrap()
        .generation_sha256()
        .map_or_else(|| "none\n".to_string(), |head| format!("{head}\n"));
    fence.mark_pending().unwrap();
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("manifest-name"), b"project.acaprj\n").unwrap();
    fs::write(journal.join("original-manifest.acaprj"), &original).unwrap();
    fs::write(journal.join("candidate-manifest.acaprj"), &candidate).unwrap();
    fs::write(journal.join("original-head"), head).unwrap();
    fs::write(&manifest, b"[project]\n").unwrap();
    drop(fence);

    let failed = handle.dispatch(request.clone());
    assert!(failed.error.unwrap().message.contains("edited outside"));
    assert!(handle.read().snapshot.package_refresh_recovery_pending);
    assert!(journal.is_dir());

    fs::write(&manifest, &candidate).unwrap();
    let unchanged = handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_SUMMARY));
    assert!(unchanged.error.is_none(), "session query: {unchanged:?}");
    assert!(journal.is_dir(), "a pure query must not perform recovery");
    assert!(handle.read().snapshot.package_refresh_recovery_pending);

    let recovered = handle.dispatch(request);
    assert_eq!(recovered, before);
    assert!(!handle.read().snapshot.package_refresh_recovery_pending);
    assert_eq!(fs::read(&manifest).unwrap(), original);
    assert!(!journal.exists());
    assert!(
        handle
            .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_SNAPSHOT))
            .error
            .is_none()
    );
    thread.stop().unwrap();
}

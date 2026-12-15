use super::*;

#[test]
fn a_session_hands_the_worker_it_was_opened_with_to_its_package_refresh_service() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    drop(EditorSession::create_project(&project, None).unwrap());
    let worker = temp.path().join("acacia-import-worker");
    std::fs::copy(crate::project::fixture_worker_executable(), &worker).unwrap();
    let (mut session, _) = EditorSession::open_project(&project, Some(&worker)).unwrap();
    session.reload_package_refresh_state().unwrap();

    std::fs::remove_file(&worker).unwrap();
    let error = session.reload_package_refresh_state().unwrap_err();
    assert!(
        error.to_string().contains(worker.to_str().unwrap()),
        "the refresh must start the session's worker, not another: {error}"
    );
}

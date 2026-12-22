use super::*;

#[test]
fn compound_mutations_publish_before_their_result_is_returned() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let version = handle.version();

    let result = handle.with_session(|session| {
        session.lock_script_reload();
        Err::<(), _>("later operation failed")
    });

    assert_eq!(result, Some(Err("later operation failed")));
    assert!(handle.version() > version);
    let response = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
    ));
    assert_eq!(locked_flag(&response), Some(true));
    thread.stop().unwrap();
    assert!(handle.read().snapshot.script_reload_locked);
}

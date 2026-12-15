use super::*;
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::SessionThread;

#[test]
fn cancel_clears_previewing_and_fails_when_services_are_stopped() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("tween-cancel");
    let thread = SessionThread::spawn(move || EditorSession::create_project(&project, None).unwrap().0).unwrap();
    let handle = thread.handle();

    let mut controls = TweenControls::default();
    assert!(controls.cancel(&handle).is_ok());

    controls.previewing = true;
    let error = controls.cancel(&handle).unwrap_err();
    assert!(matches!(error, ShellActionError::ServicesUnavailable), "{error}");
    assert!(!controls.is_previewing());

    thread.stop().unwrap();
    assert!(controls.cancel(&handle).is_ok());
    controls.previewing = true;
    assert!(controls.cancel(&handle).is_err());
    assert!(!controls.is_previewing());
}

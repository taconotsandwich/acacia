use super::*;
use acacia_editor_protocol::editor_lock::EditorPresence;

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn an_open_editor_that_answers_is_found_whatever_its_kind() {
    for mode in [HostMode::Live, HostMode::Headless] {
        let project = tempfile::tempdir().unwrap();
        let project = project.path();
        assert_eq!(block_on(socket_of_open_editor(project)).unwrap(), None);
        let presence = EditorPresence::open(project, mode).unwrap();
        let socket = project.join("editor.sock");
        presence
            .answer_on(Some(EditorEndpoint {
                session: "open".into(),
                socket: socket.clone(),
            }))
            .unwrap();
        assert_eq!(block_on(socket_of_open_editor(project)).unwrap(), Some(socket));
        drop(presence);
        assert_eq!(block_on(socket_of_open_editor(project)).unwrap(), None);
    }
}

#[test]
fn only_a_headless_editor_without_a_socket_is_waited_for() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let look = || block_on(async { tokio::time::timeout(LOOK_INTERVAL * 3, socket_of_open_editor(project)).await });

    let headless = EditorPresence::open(project, HostMode::Headless).unwrap();
    assert!(look().is_err(), "a headless editor that is starting was not waited for");
    drop(headless);

    let _windowed = EditorPresence::open(project, HostMode::Live).unwrap();
    let error = look().expect("a windowed editor is not waited for").unwrap_err();
    assert!(
        matches!(&error, Error::EditorLock(EditorLockError::AlreadyOpen { .. })),
        "{error}"
    );
}

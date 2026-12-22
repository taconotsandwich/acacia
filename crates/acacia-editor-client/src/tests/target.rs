use super::*;
use acacia_editor_protocol::editor_lock::{editor_dir, lock_path, EditorEndpoint, EditorPresence};

fn resolve(project: &Path, mode: HostMode, session: Option<&str>) -> Result<EditorClient, EditorClientError> {
    resolve_target(
        None,
        Target {
            mode,
            project: Some(project.to_path_buf()),
            session: session.map(str::to_owned),
        },
    )
}

fn assert_no_match(resolved: Result<EditorClient, EditorClientError>, expected: HostMode) {
    let error = resolved.err().expect("no editor matches");
    assert!(
        matches!(&error, EditorClientError::NoMatchingSession { mode } if *mode == expected),
        "{error}"
    );
}

#[test]
fn the_editor_that_answers_is_found_from_the_project_alone() {
    for (mode, other) in [
        (HostMode::Live, HostMode::Headless),
        (HostMode::Headless, HostMode::Live),
    ] {
        let project = tempfile::tempdir().unwrap();
        let project = project.path();
        assert_no_match(resolve(project, mode, None), mode);
        let presence = EditorPresence::open(project, mode).unwrap();
        assert_no_match(resolve(project, mode, None), mode);

        let socket = project.join("editor.sock");
        presence
            .answer_on(Some(EditorEndpoint {
                session: "known".into(),
                socket: socket.clone(),
            }))
            .unwrap();
        for session in [None, Some("known")] {
            assert_eq!(resolve(project, mode, session).unwrap().socket_path(), socket);
        }
        assert_no_match(resolve(project, mode, Some("another")), mode);
        assert_no_match(resolve(project, other, None), other);

        drop(presence);
        assert_no_match(resolve(project, mode, None), mode);
    }
}

#[test]
fn a_socket_is_taken_at_its_word_and_no_selector_at_all_is_an_error() {
    let target = Target {
        mode: HostMode::Live,
        project: None,
        session: None,
    };
    let socket = PathBuf::from("/run/editor.sock");
    let client = resolve_target(Some(socket.clone()), target.clone()).unwrap();
    assert_eq!(client.socket_path(), socket);
    let error = resolve_target(None, target).err().unwrap();
    assert!(matches!(error, EditorClientError::MissingTargetSelector), "{error}");
}

#[cfg(unix)]
#[test]
fn a_lock_that_cannot_be_looked_at_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(editor_dir(project.path())).unwrap();
    std::os::unix::fs::symlink("editor.lock", lock_path(project.path())).unwrap();
    let error = resolve(project.path(), HostMode::Live, None).err().unwrap();
    assert!(
        matches!(&error, EditorClientError::EditorLock { project: named, .. } if named == project.path()),
        "{error}"
    );
    assert!(error.to_string().contains(&project.path().display().to_string()));
    assert!(std::error::Error::source(&error).is_some());
}

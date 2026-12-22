use super::*;
use acacia_editor_protocol::editor_lock::{
    editor_dir, lock_path, record_path, EditorEndpoint, EditorPresence, HostMode,
};

fn resolve(project: &Path) -> Result<EditorClient, EditorClientError> {
    resolve_target(None, Some(project.to_path_buf()))
}

fn assert_no_editor(project: &Path) {
    let error = resolve(project).err().expect("no editor has the project open");
    assert!(
        matches!(&error, EditorClientError::NoOpenEditor { project: named } if named == project),
        "{error}"
    );
    assert!(error.to_string().contains(&project.display().to_string()), "{error}");
}

#[test]
fn the_open_editor_is_found_from_the_project_alone_windowed_or_headless() {
    for mode in [HostMode::Live, HostMode::Headless] {
        let project = tempfile::tempdir().unwrap();
        let project = project.path();
        assert_no_editor(project);
        let presence = EditorPresence::open(project, mode).unwrap();
        let socket = project.join("editor.sock");
        presence
            .answer_on(Some(EditorEndpoint {
                session: "known".into(),
                socket: socket.clone(),
            }))
            .unwrap();
        assert_eq!(resolve(project).unwrap().socket_path(), socket);

        let record = std::fs::read(record_path(project)).unwrap();
        drop(presence);
        std::fs::write(record_path(project), record).unwrap();
        assert_no_editor(project);
    }
}

#[test]
fn an_open_editor_that_does_not_answer_is_named() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let _presence = EditorPresence::open(project, HostMode::Live).unwrap();
    let error = resolve(project).err().unwrap();
    assert!(
        matches!(&error, EditorClientError::EditorNotAnswering { project: named, .. } if named == project),
        "{error}"
    );
    let editor = format!("the windowed editor with process id {}", std::process::id());
    assert!(error.to_string().contains(&editor), "{error}");
}

#[test]
fn a_socket_is_taken_at_its_word_and_no_selector_at_all_is_an_error() {
    let socket = PathBuf::from("/run/editor.sock");
    let project = tempfile::tempdir().unwrap();
    for project in [None, Some(project.path().to_path_buf())] {
        let client = resolve_target(Some(socket.clone()), project).unwrap();
        assert_eq!(client.socket_path(), socket);
    }
    let error = resolve_target(None, None).err().unwrap();
    assert!(matches!(error, EditorClientError::MissingTargetSelector), "{error}");
}

#[test]
fn a_target_refuses_an_editor_with_another_project_or_none_open() {
    let (expected, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let registration = |project: Option<&Path>| SessionRegistration {
        session: "known".into(),
        mode: "live".into(),
        pid: None,
        project: project.map(Path::to_path_buf),
        socket: None,
    };
    let target = Target {
        project: Some(expected.path().to_path_buf()),
    };
    target.validate(&registration(Some(expected.path()))).unwrap();
    let error = target.validate(&registration(Some(other.path()))).unwrap_err();
    assert!(matches!(error, EditorClientError::DifferentProjectOpen), "{error}");
    let error = target.validate(&registration(None)).unwrap_err();
    assert!(matches!(error, EditorClientError::SessionHasNoProject), "{error}");

    let any = Target { project: None };
    any.validate(&registration(None)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_lock_that_cannot_be_looked_at_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(editor_dir(project.path())).unwrap();
    std::os::unix::fs::symlink("editor.lock", lock_path(project.path())).unwrap();
    let error = resolve(project.path()).err().unwrap();
    assert!(
        matches!(&error, EditorClientError::EditorLock { project: named, .. } if named == project.path()),
        "{error}"
    );
    assert!(error.to_string().contains(&project.path().display().to_string()));
    assert!(std::error::Error::source(&error).is_some());
}

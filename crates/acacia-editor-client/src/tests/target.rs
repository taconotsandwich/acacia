use super::*;
use acacia_editor_protocol::editor_lock::{editor_dir, lock_path, record_path, EditorEndpoint, EditorPresence};
use acacia_editor_protocol::routes::api;
use acacia_editor_protocol::{encode_response, EditorHostErrorKind, EditorHostValue};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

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

fn project() -> tempfile::TempDir {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    tempfile::tempdir().unwrap()
}

fn name_socket(presence: &EditorPresence, project: &Path) {
    presence
        .answer_on(Some(EditorEndpoint {
            session: "known".into(),
            socket: project.join("editor.sock"),
        }))
        .unwrap();
}

/// Answer as the editor that has `project` open: the question which session it
/// is each time it is asked, and each other request with the next of `replies`.
/// A `None` hangs up. Answers with those other requests once `replies` ran out.
fn serve(project: &Path, replies: Vec<Option<Value>>) -> tokio::task::JoinHandle<Vec<Value>> {
    let listener = UnixListener::bind(project.join("editor.sock")).unwrap();
    let status = json!({"result":{"value":{"session":"known","mode":"live","project":project}}});
    tokio::spawn(async move {
        let mut replies = replies.into_iter();
        let mut requests = Vec::new();
        while replies.len() > 0 {
            let mut conn = BufReader::new(listener.accept().await.unwrap().0);
            let mut line = String::new();
            while conn.read_line(&mut line).await.unwrap() > 0 {
                let request: Value = serde_json::from_str(&line).unwrap();
                line.clear();
                let reply = if request["arguments"]["operation"] == api::EDITOR_SESSION_STATUS {
                    EditorHostResponse::success(Some(EditorHostValue::from_json(status.clone())))
                } else {
                    requests.push(request);
                    match replies.next().flatten() {
                        Some(reply) => serde_json::from_value(reply).unwrap(),
                        None => break,
                    }
                };
                let reply = format!("{}\n", encode_response(&reply).unwrap());
                conn.get_mut().write_all(reply.as_bytes()).await.unwrap();
            }
        }
        requests
    })
}

fn refused(code: &str) -> Value {
    let mut refused = EditorHostResponse::error(EditorHostErrorKind::State, code);
    refused.value = Some(EditorHostValue::from_json(
        json!({"error":{"code":code,"message":"Fixture"}}),
    ));
    json!(refused)
}

async fn ask(project: &Path) -> Result<Option<EditorHostResponse>, EditorClientError> {
    let edit = json!({"operation": "fixture.edit"});
    let answer = ask_open_editor(project, api::AGENTIC_RUN, edit).await?;
    Ok(answer.map(|(_, response)| response))
}

#[tokio::test]
async fn an_editor_that_closes_between_the_look_and_the_request_was_asked_nothing() {
    let project = project();
    let project = project.path();
    assert!(ask(project).await.unwrap().is_none(), "no editor was ever open");
    let presence = EditorPresence::open(project, HostMode::Live).unwrap();
    // The record names a socket nobody answers on any longer.
    name_socket(&presence, project);
    let close = async {
        tokio::time::sleep(LOOK_INTERVAL * 3).await;
        drop(presence);
    };
    let (answer, ()) = tokio::join!(ask(project), close);
    assert!(answer.unwrap().is_none());
}

#[tokio::test]
async fn a_headless_editor_that_is_starting_is_waited_for() {
    let project = project();
    let project = project.path();
    let presence = EditorPresence::open(project, HostMode::Headless).unwrap();
    let start = async {
        tokio::time::sleep(LOOK_INTERVAL * 3).await;
        let requests = serve(project, vec![Some(refused("busy"))]);
        name_socket(&presence, project);
        requests.await.unwrap()
    };
    let (answer, requests) = tokio::join!(ask(project), start);
    assert_eq!(refusal_of(&answer.unwrap().unwrap()).unwrap().code, "busy");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["target"]["session"], "known");
}

#[tokio::test(start_paused = true)]
async fn an_editor_without_a_socket_is_named_at_once_when_windowed_and_in_the_end_when_headless() {
    for (mode, waits) in [(HostMode::Live, false), (HostMode::Headless, true)] {
        let project = project();
        let _presence = EditorPresence::open(project.path(), mode).unwrap();
        let asked = Instant::now();
        let error = ask(project.path()).await.unwrap_err();
        assert!(matches!(error, EditorClientError::EditorNotAnswering { .. }), "{error}");
        assert_eq!(asked.elapsed() >= SETTLE_WAIT, waits, "{error}");
    }
}

#[tokio::test]
async fn a_run_is_sent_again_after_a_refusal_to_take_work_and_never_after_a_lost_reply() {
    let project = project();
    let project = project.path();
    let presence = EditorPresence::open(project, HostMode::Live).unwrap();
    let requests = serve(project, vec![Some(refused("session_retiring")), None]);
    name_socket(&presence, project);
    let error = ask(project).await.unwrap_err();
    assert!(matches!(error, EditorClientError::UncertainMutation { .. }), "{error}");
    assert_eq!(requests.await.unwrap().len(), 2);
}

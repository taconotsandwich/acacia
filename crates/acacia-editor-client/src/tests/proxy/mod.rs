//! The proxy on its own, against a `tokio::net::UnixListener` standing in for
//! the shell. Each stub connection serves at most one request and then hangs
//! up, which is what a shell that exits between two tool calls looks like from
//! this side of the socket -- so the reconnect-once path is exercised without
//! an editor or an MCP session in the way.

use super::*;
use acacia_editor_protocol::routes::api;

use serde_json::{json, Value};
use tokio::net::UnixListener;

/// A success envelope in the editor session wire shape, tagged with `message`
/// so a reply can be traced back to the connection that produced it.
fn success_line(message: &str) -> String {
    let mut line = json!({
        "value": Value::Null,
        "error": Value::Null,
        "message": message,
        "refreshHints": []
    })
    .to_string();
    line.push('\n');
    line
}

/// Accept one connection per entry of `replies`, read its request line, and
/// answer it -- or, for a `None`, hang up without answering.
async fn serve(listener: UnixListener, replies: Vec<Option<String>>) {
    for reply in replies {
        let (stream, _) = listener.accept().await.unwrap();
        let mut conn = BufReader::new(stream);
        let mut line = String::new();
        conn.read_line(&mut line).await.unwrap();
        if let Some(reply) = reply {
            let stream = conn.get_mut();
            stream.write_all(reply.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
        }
    }
}

/// The job `session:1` as an editor reports it.
fn job(status: &str) -> Value {
    json!({
        "jobId":"session:1",
        "label":"Fixture",
        "status":status,
        "progressPercent":0,
        "message":"",
        "cancellationRequested":false
    })
}

fn stub_socket(dir: &tempfile::TempDir) -> (PathBuf, UnixListener) {
    initialize_editor_registry();
    let socket = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    (socket, listener)
}

#[tokio::test]
async fn a_dead_connection_reconnects_and_retries_the_request_once() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![None, Some(success_line("second connection"))]));

    let mut proxy = EditorClient::new(socket);
    let response = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_LIST))
        .await
        .expect("the retry on a fresh connection must succeed");

    assert!(response.is_success(), "{response:?}");
    assert_eq!(response.message, "second connection");
    shell.await.unwrap();
}

#[tokio::test]
async fn a_second_failure_surfaces_the_error_instead_of_retrying_again() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    // Three connections are on offer and only the first two hang up, so a third
    // attempt would succeed: reaching the error proves the proxy stopped at two.
    let shell = tokio::spawn(serve(
        listener,
        vec![None, None, Some(success_line("third connection"))],
    ));

    let mut proxy = EditorClient::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_LIST))
        .await
        .unwrap_err();

    assert!(matches!(error, EditorClientError::ConnectionClosed), "{error}");
    shell.abort();
}

#[tokio::test]
async fn a_missing_socket_fails_without_a_retry_and_names_the_path() {
    initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");
    let mut proxy = EditorClient::new(socket.clone());

    let error = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_LIST))
        .await
        .unwrap_err();

    assert!(
        matches!(&error, EditorClientError::Connect { socket: path, .. } if path == &socket),
        "{error}"
    );
}

#[tokio::test]
async fn unacknowledged_mutations_are_not_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![None, Some(success_line("next request"))]));
    let mut proxy = EditorClient::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_RUN))
        .await
        .expect_err("an edit with a lost reply must not be replayed");
    assert!(
        matches!(&error, EditorClientError::UncertainMutation { api, .. } if api == api::AGENTIC_RUN),
        "{error}"
    );
    let response = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_LIST))
        .await
        .expect("the next request must use a fresh connection");
    assert_eq!(response.message, "next request");
    shell.await.unwrap();
}

/// The line an editor serving `session` answers `Acacia.Editor.Session.Status`
/// with.
fn status_line(session: &str, project: Option<&Path>) -> String {
    let mut job = job("succeeded");
    job["result"] = json!({"value":{"session":session,"mode":"live","project":project,"ready":true}});
    let reply = json!({"value":job,"error":null,"message":"","refreshHints":[]});
    format!("{reply}\n")
}

#[tokio::test]
async fn asking_which_session_answers_is_repeated_after_a_lost_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![None, Some(status_line("first", None))]));
    let mut client = EditorClient::new(socket);

    let registration = client.identify().await.expect("a question is safe to ask again");

    assert_eq!(registration.session, "first");
    assert_eq!(registration.mode, "live");
    assert_eq!(registration.project, None);
    shell.await.unwrap();
}

#[tokio::test]
async fn a_targeted_client_refuses_a_session_without_an_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![Some(status_line("", None))]));
    let mut client = EditorClient::targeted(socket, None);

    let error = client.identify().await.unwrap_err();

    assert!(matches!(error, EditorClientError::MissingSessionIdentity), "{error}");
    shell.await.unwrap();
}

#[tokio::test]
async fn request_rejects_plain_routes_without_sending_and_names_run() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let mut proxy = EditorClient::new(socket);
    for route in [api::EDITOR_SESSION_SNAPSHOT, "unknown.extension.command"] {
        let error = proxy
            .request(&EditorHostRequest::new(route))
            .await
            .expect_err("plain routes must be rejected before connecting");
        assert!(
            matches!(&error, EditorClientError::UnsupportedSocketVerb { api } if api == route),
            "{error}"
        );
        assert!(error.to_string().contains(api::AGENTIC_RUN), "{error}");
        assert!(error.to_string().contains("run"), "{error}");
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
            .await
            .is_err(),
        "rejected plain routes must never contact the socket"
    );
}

#[tokio::test]
async fn waiting_reconnects_by_job_id_and_returns_retained_failures_without_events() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let server = tokio::spawn(async move {
        for status in ["running", "failed"] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut conn = BufReader::new(stream);
            let mut line = String::new();
            conn.read_line(&mut line).await.unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["api"], api::AGENTIC_OBSERVE);
            assert_eq!(request["arguments"]["jobId"], "session:1");
            let mut job = job(status);
            job["result"] = json!({"error":{"code":"fixture","message":"Expected"}});
            let reply = json!({"value":{"events":[],"cursor":"session:2","gap":false,"job":job},"error":null,"message":"","refreshHints":[]});
            conn.get_mut().write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            // Closing the connection forces a query reconnect. A submission
            // here would duplicate work and fail the request assertion above.
        }
    });
    let mut client = EditorClient::new(socket);
    let response = tokio::time::timeout(std::time::Duration::from_secs(3), client.wait_for_job("session:1"))
        .await
        .unwrap()
        .unwrap();
    assert!(!response.is_success());
    let job = serde_json::to_value(response.value).unwrap();
    assert_eq!(job["result"]["error"]["code"], "fixture");
    server.await.unwrap();
}

#[tokio::test]
async fn a_wait_ends_at_every_terminal_status() {
    for status in ["succeeded", "failed", "cancelled", "abandoned", "interrupted"] {
        let dir = tempfile::tempdir().unwrap();
        let (socket, listener) = stub_socket(&dir);
        let job = job(status);
        let reply = json!({"value":{"events":[],"cursor":"session:2","gap":false,"job":job},"error":null,"message":"","refreshHints":[]});
        let server = tokio::spawn(serve(listener, vec![Some(format!("{reply}\n"))]));
        let mut client = EditorClient::new(socket);
        // No event to report, so only the status can end this wait early.
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            client.invoke(api::AGENTIC_OBSERVE, json!({"jobId":"session:1","waitMs":30000})),
        )
        .await
        .unwrap_or_else(|_| panic!("a {status} job left the wait running"))
        .unwrap();
        assert!(response.is_success(), "{status}: {response:?}");
        server.await.unwrap();
    }
}

#[tokio::test]
async fn malformed_mutation_replies_are_not_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![Some("invalid JSON\n".to_string())]));
    let mut proxy = EditorClient::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_RUN))
        .await
        .unwrap_err();
    assert!(
        matches!(
            &error,
            EditorClientError::UncertainMutation { source, .. }
                if matches!(source.as_ref(), EditorClientError::InvalidResponseJson(_))
        ),
        "{error}"
    );
    shell.await.unwrap();
}

#[tokio::test]
async fn a_socket_another_user_serves_gets_no_request() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).await.unwrap();
        line
    });
    let mut proxy = EditorClient::new(socket);
    proxy.user = acacia_paths::runtime::current_user().wrapping_add(1);

    let error = proxy
        .request(&EditorHostRequest::new(api::AGENTIC_LIST))
        .await
        .unwrap_err();

    assert!(matches!(error, EditorClientError::DifferentUser { .. }), "{error}");
    drop(proxy);
    assert_eq!(
        shell.await.unwrap(),
        "",
        "the endpoint must not receive a single request byte"
    );
}

#[tokio::test]
async fn targeted_edits_carry_identity_and_forks_reject_replacement_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let project = std::env::current_dir().unwrap().canonicalize().unwrap();
    let expected_project = project.clone();
    let server = tokio::spawn(async move {
        for session in ["first", "replacement"] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut conn = BufReader::new(stream);
            let mut line = String::new();
            conn.read_line(&mut line).await.unwrap();
            let question: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(question["api"], api::AGENTIC_RUN);
            assert_eq!(question["arguments"]["operation"], api::EDITOR_SESSION_STATUS);
            assert_eq!(question["target"], Value::Null, "the session is not known yet");
            let reply = status_line(session, Some(&project));
            conn.get_mut().write_all(reply.as_bytes()).await.unwrap();
            if session == "first" {
                line.clear();
                conn.read_line(&mut line).await.unwrap();
                let request: EditorHostRequest = serde_json::from_str(&line).unwrap();
                assert_eq!(request.api, api::AGENTIC_RUN);
                let target = request.target.unwrap();
                assert_eq!(target.session, "first");
                assert_eq!(target.project.as_ref(), Some(&expected_project));
                // The operation was submitted but its acknowledgement is lost.
            }
        }
    });
    let mut client = EditorClient::targeted(socket, Some(".".into()));
    let error = client
        .invoke(api::AGENTIC_RUN, json!({"operation":"fixture.edit"}))
        .await
        .unwrap_err();
    assert!(matches!(error, EditorClientError::UncertainMutation { .. }), "{error}");
    let error = client.fork().invoke(api::AGENTIC_LIST, json!({})).await.unwrap_err();
    assert!(matches!(error, EditorClientError::SessionChanged), "{error}");
    server.await.unwrap();
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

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

fn stub_socket(dir: &tempfile::TempDir) -> (PathBuf, UnixListener) {
    let socket = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    (socket, listener)
}

#[tokio::test]
async fn a_dead_connection_reconnects_and_retries_the_request_once() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(
        listener,
        vec![None, Some(success_line("second connection"))],
    ));

    let proxy = ShellProxy::new(socket);
    let response = proxy
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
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

    let proxy = ShellProxy::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap_err();

    assert_eq!(error, "editor closed the control connection");
    shell.abort();
}

#[tokio::test]
async fn a_missing_socket_fails_without_a_retry_and_names_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");
    let proxy = ShellProxy::new(socket.clone());

    let error = proxy
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap_err();

    assert!(
        error.starts_with(&format!(
            "cannot connect to editor control socket {}",
            socket.display()
        )),
        "{error}"
    );
}

#[tokio::test]
async fn unacknowledged_mutations_are_not_replayed() {
    for route in [
        api::WORLD_SELECTION_SET,
        api::WORLD_WORLD_NODES_CREATE_NODE,
        api::GAME_VIEW_SEND_INPUT,
        "unknown.extension.command",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (socket, listener) = stub_socket(&dir);
        let shell = tokio::spawn(serve(
            listener,
            vec![None, Some(success_line("next request"))],
        ));
        let proxy = ShellProxy::new(socket);
        let error = proxy
            .request(&EditorHostRequest::new(route))
            .await
            .expect_err("an edit with a lost reply must not be replayed");
        assert!(error.contains("execution of"), "{error}");
        assert!(
            error.contains("is uncertain; request was not replayed"),
            "{error}"
        );
        let response = proxy
            .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
            .await
            .expect("the next request must use a fresh connection");
        assert_eq!(response.message, "next request");
        shell.await.unwrap();
    }
}

#[tokio::test]
async fn malformed_mutation_replies_are_not_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let (socket, listener) = stub_socket(&dir);
    let shell = tokio::spawn(serve(listener, vec![Some("invalid JSON\n".to_string())]));
    let proxy = ShellProxy::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new(api::WORLD_WORLD_NODES_CREATE_NODE))
        .await
        .unwrap_err();
    assert!(
        error.starts_with("invalid response JSON from editor:"),
        "{error}"
    );
    assert!(error.contains("request was not replayed"), "{error}");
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
    let stranger = acacia_paths::runtime::current_user().wrapping_add(1);
    let proxy = ShellProxy::for_user(socket, stranger);

    let error = proxy
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap_err();

    assert!(error.contains("is served by another user"), "{error}");
    drop(proxy);
    assert_eq!(
        shell.await.unwrap(),
        "",
        "the endpoint must not receive a single request byte"
    );
}

/// A Session reply naming the project an editor has open.
fn session_line(project: &str) -> String {
    let mut line = json!({
        "value": { "projectPath": project },
        "error": Value::Null,
        "message": "",
        "refreshHints": []
    })
    .to_string();
    line.push('\n');
    line
}

fn only_editor_in(dir: &tempfile::TempDir) -> ShellProxy {
    ShellProxy::new(EditorTarget::OnlyEditorIn(dir.path().to_path_buf()))
}

#[tokio::test]
async fn the_one_serving_editor_is_found_past_a_socket_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    drop(UnixListener::bind(dir.path().join("editor-0000000000000000.sock")).unwrap());
    let listener = UnixListener::bind(dir.path().join("editor-1111111111111111.sock")).unwrap();
    let shell = tokio::spawn(serve(listener, vec![Some(success_line("the only editor"))]));

    let response = only_editor_in(&dir)
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .expect("the serving editor answers");

    assert_eq!(response.message, "the only editor");
    shell.await.unwrap();
}

#[tokio::test]
async fn with_no_editor_serving_the_call_says_how_to_start_one() {
    let dir = tempfile::tempdir().unwrap();

    let error = only_editor_in(&dir)
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap_err();

    assert!(error.contains("no editor is serving"), "{error}");
    assert!(error.contains("--serve"), "{error}");
}

#[tokio::test]
async fn several_serving_editors_are_named_instead_of_guessed() {
    let dir = tempfile::tempdir().unwrap();
    let mut editors = Vec::new();
    for (name, project) in [
        ("editor-aaaaaaaaaaaaaaaa.sock", "/projects/first"),
        ("editor-bbbbbbbbbbbbbbbb.sock", "/projects/second"),
    ] {
        let listener = UnixListener::bind(dir.path().join(name)).unwrap();
        editors.push(tokio::spawn(serve(
            listener,
            vec![Some(session_line(project))],
        )));
    }

    let error = only_editor_in(&dir)
        .request(&EditorHostRequest::new(api::WORLD_WORLD_NODES_CREATE_NODE))
        .await
        .unwrap_err();

    assert!(error.starts_with("2 editors are serving"), "{error}");
    for expected in ["/projects/first", "/projects/second", "--project"] {
        assert!(error.contains(expected), "{error}");
    }
    for editor in editors {
        editor.await.unwrap();
    }
}

//! The proxy on its own, against a `tokio::net::UnixListener` standing in for
//! the shell. Each stub connection serves at most one request and then hangs
//! up, which is what a shell that exits between two tool calls looks like from
//! this side of the socket -- so the reconnect-once path is exercised without
//! an editor or an MCP session in the way.

use super::*;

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

    let mut proxy = ShellProxy::new(socket);
    let response = proxy
        .request(&EditorHostRequest::new("Headless.Snapshot"))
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

    let mut proxy = ShellProxy::new(socket);
    let error = proxy
        .request(&EditorHostRequest::new("Headless.Snapshot"))
        .await
        .unwrap_err();

    assert_eq!(error, "editor closed the control connection");
    shell.abort();
}

#[tokio::test]
async fn a_missing_socket_fails_without_a_retry_and_names_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");
    let mut proxy = ShellProxy::new(socket.clone());

    let error = proxy
        .request(&EditorHostRequest::new("Headless.Snapshot"))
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

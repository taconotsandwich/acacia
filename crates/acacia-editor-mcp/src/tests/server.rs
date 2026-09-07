use super::*;
use std::future::{poll_fn, Future};
use std::task::Poll;

use acacia_editor_protocol::{routes::api, EditorHostRequest};
use rmcp::ServiceExt;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

#[tokio::test]
async fn invalid_tool_arguments_are_rejected_while_the_editor_is_busy() {
    let server = EditorMcpServer::new(ShellProxy::new("/unused.sock".into()));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    let connection = server.proxy.lock().await;
    tokio::time::pause();
    for (name, arguments, expected) in [
        ("editor.nope", json!({}), "unknown tool"),
        ("editor.select", json!({}), "requires a string 'node'"),
        ("editor.describe", json!({ "api": 42 }), "string 'api'"),
    ] {
        let request =
            CallToolRequestParams::new(name).with_arguments(arguments.as_object().unwrap().clone());
        let context =
            RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
        let response =
            tokio::time::timeout(Duration::from_secs(1), server.call_tool(request, context))
                .await
                .expect("invalid calls must not wait for the editor")
                .unwrap();
        let CallToolResponse::Complete(response) = response else {
            panic!("invalid calls must return a tool error");
        };
        let response = serde_json::to_value(response).unwrap();
        assert_eq!(response["isError"], true, "{response}");
        assert!(
            response["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{response}"
        );
    }
    tokio::time::resume();
    drop(connection);
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
}

#[tokio::test]
async fn an_expired_queued_edit_cannot_start_when_the_connection_becomes_available() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let editor = tokio::spawn(async move {
        let mut edits = 0;
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            loop {
                line.clear();
                if stream.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let request: Value = serde_json::from_str(&line).unwrap();
                if request["api"] == api::WORLD_SELECTION_SET {
                    edits += 1;
                }
                let response = json!({
                    "value": edits, "error": null, "message": "", "refreshHints": []
                });
                if stream
                    .get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    });
    let server = EditorMcpServer::new(ShellProxy::new(path));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    let context = RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
    let mut connection = server.proxy.lock().await;
    connection
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap();

    tokio::time::pause();
    let request = CallToolRequestParams::new("editor.select")
        .with_arguments(json!({ "node": "node-42" }).as_object().unwrap().clone());
    let queued = server.call_tool(request, context);
    tokio::pin!(queued);
    // Register the queued call, then make both its deadline and the cached
    // connection ready before it is polled again, as after a busy event loop.
    poll_fn(|cx| {
        assert!(queued.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    tokio::time::advance(REQUEST_TIMEOUT + Duration::from_secs(1)).await;
    tokio::time::resume();
    drop(connection);
    let CallToolResponse::Complete(response) = queued.await.unwrap() else {
        panic!("an expired edit must finish with a tool error");
    };
    let response = serde_json::to_value(response).unwrap();
    assert_eq!(response["isError"], true, "{response}");
    assert!(response["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("timed out"));

    let snapshot = server
        .proxy
        .lock()
        .await
        .request(&EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(snapshot.value).unwrap(), json!(0));
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
    editor.abort();
    assert!(editor.await.unwrap_err().is_cancelled());
}

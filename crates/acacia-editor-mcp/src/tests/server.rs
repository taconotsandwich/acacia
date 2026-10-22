use super::*;

use acacia_editor_protocol::routes::api;
use rmcp::ServiceExt;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

fn tool_call(name: &str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_owned())
        .with_arguments(arguments.as_object().unwrap().clone())
}

async fn read_request(stream: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    serde_json::from_str(&line).unwrap()
}

async fn reply(stream: &mut BufReader<UnixStream>, value: Value) {
    let reply = json!({ "value": value, "error": null, "message": "", "refreshHints": [] });
    stream
        .get_mut()
        .write_all(format!("{reply}\n").as_bytes())
        .await
        .unwrap();
}

#[tokio::test]
async fn invalid_tool_arguments_are_rejected_while_the_editor_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let server = EditorMcpServer::new(ShellProxy::new(path));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    // An edit the editor never answers keeps it busy.
    let busy = tokio::spawn({
        let server = server.clone();
        let context =
            RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
        async move {
            let _ = server
                .call_tool(tool_call("editor.select", json!({ "node": "n1" })), context)
                .await;
        }
    });
    let (stream, _) = listener.accept().await.unwrap();
    let mut stream = BufReader::new(stream);
    assert_eq!(
        read_request(&mut stream).await["api"],
        api::WORLD_SELECTION_SET
    );

    tokio::time::pause();
    for (name, arguments, expected) in [
        ("editor.nope", json!({}), "unknown tool"),
        ("editor.select", json!({}), "requires a string 'node'"),
        ("editor.describe", json!({ "api": 42 }), "string 'api'"),
    ] {
        let context =
            RequestContext::new(rmcp::model::RequestId::Number(2), running.peer().clone());
        let response = tokio::time::timeout(
            Duration::from_secs(1),
            server.call_tool(tool_call(name, arguments), context),
        )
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
    busy.abort();
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
}

/// The editor answers the second call while it still holds the first: with
/// calls queued on one connection, neither would ever finish.
#[tokio::test]
async fn a_call_does_not_wait_for_another_call_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let editor = tokio::spawn(async move {
        let (held, _) = listener.accept().await.unwrap();
        let mut held = BufReader::new(held);
        assert_eq!(
            read_request(&mut held).await["api"],
            api::WORLD_SELECTION_SET
        );
        let (other, _) = listener.accept().await.unwrap();
        let mut other = BufReader::new(other);
        assert_eq!(
            read_request(&mut other).await["api"],
            api::HEADLESS_SNAPSHOT
        );
        reply(&mut other, json!("second")).await;
        reply(&mut held, json!("first")).await;
    });
    let server = EditorMcpServer::new(ShellProxy::new(path));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    let context =
        |id| RequestContext::new(rmcp::model::RequestId::Number(id), running.peer().clone());

    let edit = server.call_tool(
        tool_call("editor.select", json!({ "node": "n1" })),
        context(1),
    );
    let query = async {
        // Send the query once the edit is in flight.
        tokio::task::yield_now().await;
        server
            .call_tool(
                tool_call("editor.dispatch", json!({ "api": api::HEADLESS_SNAPSHOT })),
                context(2),
            )
            .await
    };
    let (edit, query) =
        tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(edit, query) })
            .await
            .expect("the query must be answered while the edit is in flight");

    for (response, value) in [(edit, "first"), (query, "second")] {
        let CallToolResponse::Complete(response) = response.unwrap() else {
            panic!("both calls must complete");
        };
        let response = serde_json::to_value(response).unwrap();
        assert_eq!(response["isError"], false, "{response}");
        assert!(
            response["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(value),
            "{response}"
        );
    }
    editor.await.unwrap();
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
}

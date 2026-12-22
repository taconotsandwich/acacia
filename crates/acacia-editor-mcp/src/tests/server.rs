use super::*;

use acacia_editor_protocol::routes::api;
use rmcp::ServiceExt;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

fn tool_call(name: &str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_owned()).with_arguments(arguments.as_object().unwrap().clone())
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
    let server = EditorMcpServer::new(EditorClient::new(path));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    // An edit the editor never answers keeps it busy.
    let busy = tokio::spawn({
        let server = server.clone();
        let context = RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
        async move {
            let _ = server
                .call_tool(
                    tool_call(
                        "run",
                        json!({ "operation": api::EDITOR_SESSION_SELECTION_SET, "args": { "node": "n1" } }),
                    ),
                    context,
                )
                .await;
        }
    });
    let (stream, _) = listener.accept().await.unwrap();
    let mut stream = BufReader::new(stream);
    assert_eq!(read_request(&mut stream).await["api"], "run");

    tokio::time::pause();
    for (name, arguments, expected) in [
        ("nope", json!({}), "Unknown tool"),
        ("run", json!({ "batch": [] }), "batch of 1"),
        ("list", json!({ "limit": "many" }), "invalid type"),
    ] {
        let context = RequestContext::new(rmcp::model::RequestId::Number(2), running.peer().clone());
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
            response["content"][0]["text"].as_str().unwrap().contains(expected),
            "{response}"
        );
    }
    tokio::time::resume();
    busy.abort();
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
}

#[tokio::test]
async fn precancelled_edits_do_not_contact_the_editor() {
    let server = EditorMcpServer::new(EditorClient::new("/unused.sock".into()));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    let context = RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
    context.ct.cancel();
    let response = server
        .call_tool(tool_call("run", json!({ "operation": "fixture.mutate" })), context)
        .await
        .unwrap();
    let CallToolResponse::Complete(response) = response else {
        panic!("a cancelled call must return a tool error");
    };
    let response = serde_json::to_value(response).unwrap();
    assert_eq!(response["isError"], true);
    assert!(
        !response["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("cannot connect")
    );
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
            read_request(&mut held).await["arguments"]["operation"],
            api::EDITOR_SESSION_SELECTION_SET
        );
        let (other, _) = listener.accept().await.unwrap();
        let mut other = BufReader::new(other);
        assert_eq!(
            read_request(&mut other).await["arguments"]["operation"],
            api::EDITOR_SESSION_SNAPSHOT
        );
        reply(&mut other, json!("second")).await;
        reply(&mut held, json!("first")).await;
    });
    let server = EditorMcpServer::new(EditorClient::new(path));
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
    let running = running.unwrap();
    let client = client.unwrap();
    let context = |id| RequestContext::new(rmcp::model::RequestId::Number(id), running.peer().clone());

    let edit = server.call_tool(
        tool_call(
            "run",
            json!({ "operation": api::EDITOR_SESSION_SELECTION_SET, "args": { "node": "n1" } }),
        ),
        context(1),
    );
    let query = async {
        // Send the query once the edit is in flight.
        tokio::task::yield_now().await;
        server
            .call_tool(
                tool_call("run", json!({ "operation": api::EDITOR_SESSION_SNAPSHOT })),
                context(2),
            )
            .await
    };
    let (edit, query) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(edit, query) })
        .await
        .expect("the query must be answered while the edit is in flight");

    for (response, value) in [(edit, "first"), (query, "second")] {
        let CallToolResponse::Complete(response) = response.unwrap() else {
            panic!("both calls must complete");
        };
        let response = serde_json::to_value(response).unwrap();
        assert_eq!(response["isError"], false, "{response}");
        assert!(
            response["content"][0]["text"].as_str().unwrap().contains(value),
            "{response}"
        );
    }
    editor.await.unwrap();
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
}

#[tokio::test]
async fn waiting_observation_does_not_hold_the_mutation_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("host.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let editor = tokio::spawn(async move {
        let mut workers = tokio::task::JoinSet::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            workers.spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                while stream.read_line(&mut line).await.unwrap() != 0 {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let value = if request["api"] == "observe" {
                        json!({"events":[],"cursor":"fixture:0","gap":false})
                    } else {
                        json!({"value":"edited"})
                    };
                    let reply = json!({"value":value,"error":null,"message":"","refreshHints":[]});
                    if stream
                        .get_mut()
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .is_err()
                    {
                        break;
                    }
                    line.clear();
                }
            });
        }
    });
    let server = EditorMcpServer::new(EditorClient::new(path));
    let (a, b) = tokio::io::duplex(1 << 16);
    let (running, client) = tokio::join!(server.clone().serve(a), ().serve(b));
    let running = running.unwrap();
    let client = client.unwrap();
    let context = RequestContext::new(rmcp::model::RequestId::Number(1), running.peer().clone());
    let cancellation = context.ct.clone();
    let observer = {
        let server = server.clone();
        tokio::spawn(async move {
            server
                .call_tool(tool_call("observe", json!({"waitMs":30000})), context)
                .await
        })
    };
    let edit = server.call_tool(
        tool_call("run", json!({"operation":"fixture.edit"})),
        RequestContext::new(rmcp::model::RequestId::Number(2), running.peer().clone()),
    );
    let reply = tokio::time::timeout(Duration::from_secs(2), edit)
        .await
        .unwrap()
        .unwrap();
    let CallToolResponse::Complete(reply) = reply else {
        panic!("Expected result");
    };
    assert_eq!(reply.is_error, Some(false));
    cancellation.cancel();
    observer.await.unwrap().unwrap();
    client.cancel().await.unwrap();
    running.cancel().await.unwrap();
    editor.abort();
    let _ = editor.await;
}

/// The editor decides what an agent reaches, and only from the caller each
/// `list` and `run` states, so this server states it however the call came.
#[tokio::test]
async fn list_and_run_state_an_agent_caller_and_observe_does_not() {
    for read_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("editor.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let editor = tokio::spawn(async move {
            let mut seen = Vec::new();
            for _ in 0..3 {
                let (stream, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                let request = read_request(&mut stream).await;
                reply(&mut stream, json!({})).await;
                seen.push((
                    request["api"].as_str().unwrap().to_owned(),
                    request["arguments"].clone(),
                ));
            }
            seen
        });
        let proxy = EditorClient::new(path);
        let server = if read_only {
            EditorMcpServer::read_only(proxy)
        } else {
            EditorMcpServer::new(proxy)
        };
        let (server_end, client_end) = tokio::io::duplex(1 << 16);
        let (running, client) = tokio::join!(server.clone().serve(server_end), ().serve(client_end));
        let running = running.unwrap();
        let client = client.unwrap();
        for (id, name, arguments) in [
            (1, "list", json!({ "caller": "client" })),
            (2, "run", json!({ "operation": api::EDITOR_SESSION_SNAPSHOT })),
            (3, "observe", json!({})),
        ] {
            let context = RequestContext::new(rmcp::model::RequestId::Number(id), running.peer().clone());
            server.call_tool(tool_call(name, arguments), context).await.unwrap();
        }
        let seen = editor.await.unwrap();
        let callers: Vec<_> = seen
            .iter()
            .map(|(api, arguments)| (api.as_str(), arguments.get("caller")))
            .collect();
        assert_eq!(
            callers,
            [
                ("list", Some(&json!("agent"))),
                ("run", Some(&json!("agent"))),
                ("observe", None)
            ],
            "read only {read_only}"
        );
        client.cancel().await.unwrap();
        running.cancel().await.unwrap();
    }
}

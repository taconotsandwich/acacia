use super::*;
use tokio::net::UnixListener;
use tokio::sync::mpsc;

fn send_tool(id: u64, route: &str) -> Value {
    json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": "editor.run", "arguments": { "operation": route } }
    })
}

fn cancel_tool(id: u64) -> Value {
    json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": id, "reason": "test cancellation" }
    })
}

/// What the stalled editor saw on one connection.
#[derive(Debug, PartialEq)]
enum Seen {
    /// An edit arrived and was never answered.
    Edit(String),
    /// The connection holding that edit was closed.
    Closed(String),
}

/// An editor that never answers an edit, and answers a snapshot query on any
/// connection with `freshConnection`.
fn stalled_editor(path: &Path) -> (mpsc::UnboundedReceiver<Seen>, JoinHandle<()>) {
    let listener = UnixListener::bind(path).unwrap();
    let (seen, events) = mpsc::unbounded_channel();
    let shell = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut stream = AsyncBufReader::new(stream);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                let operation =
                    serde_json::from_str::<Value>(&line).unwrap()["arguments"]["operation"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                if operation == api::HEADLESS_SNAPSHOT {
                    let reply = success_reply(json!({ "freshConnection": true }));
                    stream
                        .get_mut()
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                    return;
                }
                seen.send(Seen::Edit(operation.clone())).unwrap();
                line.clear();
                // An interrupted request must close its connection. Reusing it
                // could consume a late mutation reply as another call's reply.
                assert_eq!(stream.read_line(&mut line).await.unwrap(), 0);
                seen.send(Seen::Closed(operation)).unwrap();
            });
        }
    });
    (events, shell)
}

async fn next_seen(events: &mut mpsc::UnboundedReceiver<Seen>) -> Seen {
    timeout(REPLY_TIMEOUT, events.recv())
        .await
        .expect("the stalled editor saw nothing")
        .unwrap()
}

async fn assert_recovered(client: &mut McpClient) {
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "editor.run", "arguments": { "operation": api::HEADLESS_SNAPSHOT }
            }),
        )
        .await;
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let value: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["freshConnection"], true);
}

#[tokio::test]
async fn timed_out_edits_release_the_connection_without_replay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let (mut events, shell) = stalled_editor(&path);
    let (mut client, _) = McpClient::connect(EditorClient::new(path)).await;
    client
        .send(&send_tool(100, api::WORLD_WORLD_NODES_CREATE_NODE))
        .await;
    let create = api::WORLD_WORLD_NODES_CREATE_NODE.to_owned();
    assert_eq!(next_seen(&mut events).await, Seen::Edit(create.clone()));
    let ping = client.request("ping", Value::Null).await;
    assert_eq!(ping["result"], json!({}));
    tokio::time::pause();
    tokio::time::advance(crate::server::REQUEST_TIMEOUT).await;
    tokio::time::resume();
    let reply = client.receive().await;
    assert_eq!(reply["id"], 100);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("timed out")
    );
    assert_eq!(next_seen(&mut events).await, Seen::Closed(create));
    assert_recovered(&mut client).await;
    assert!(events.try_recv().is_err(), "the edit must not be replayed");
    client.shutdown().await;
    shell.abort();
}

#[tokio::test]
async fn cancellation_drops_every_edit_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let (mut events, shell) = stalled_editor(&path);
    let (mut client, _) = McpClient::connect(EditorClient::new(path)).await;
    let create = api::WORLD_WORLD_NODES_CREATE_NODE.to_owned();
    let select = api::WORLD_SELECTION_SET.to_owned();
    client.send(&send_tool(100, &create)).await;
    assert_eq!(next_seen(&mut events).await, Seen::Edit(create.clone()));
    // The second edit reaches the editor while the first is still in flight.
    client.send(&send_tool(101, &select)).await;
    assert_eq!(next_seen(&mut events).await, Seen::Edit(select.clone()));

    client.send(&cancel_tool(101)).await;
    assert_eq!(next_seen(&mut events).await, Seen::Closed(select));
    client.send(&cancel_tool(100)).await;
    assert_eq!(next_seen(&mut events).await, Seen::Closed(create));

    assert_recovered(&mut client).await;
    assert!(events.try_recv().is_err(), "no edit may be replayed");
    client.shutdown().await;
    shell.abort();
}

use super::*;
use tokio::net::UnixListener;
use tokio::sync::oneshot;

fn send_tool(id: u64, route: &str) -> Value {
    json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": "editor.dispatch", "arguments": { "api": route } }
    })
}

fn cancel_tool(id: u64) -> Value {
    json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": id, "reason": "test cancellation" }
    })
}

fn stalled_editor(path: &Path) -> (oneshot::Receiver<()>, JoinHandle<()>) {
    let listener = UnixListener::bind(path).unwrap();
    let (received, ready) = oneshot::channel();
    let shell = tokio::spawn(async move {
        let (first, _) = listener.accept().await.unwrap();
        let mut first = AsyncBufReader::new(first);
        let mut line = String::new();
        first.read_line(&mut line).await.unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap()["api"],
            api::WORLD_WORLD_NODES_CREATE_NODE
        );
        received.send(()).unwrap();
        line.clear();
        // An interrupted request must close its connection. Reusing it could
        // consume a late mutation reply as the following query's reply.
        assert_eq!(first.read_line(&mut line).await.unwrap(), 0);
        let (second, _) = listener.accept().await.unwrap();
        let mut second = AsyncBufReader::new(second);
        second.read_line(&mut line).await.unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap()["api"],
            api::HEADLESS_SNAPSHOT
        );
        second
            .get_mut()
            .write_all(
                format!("{}\n", success_reply(json!({ "freshConnection": true }))).as_bytes(),
            )
            .await
            .unwrap();
    });
    (ready, shell)
}

async fn assert_recovered(client: &mut McpClient) {
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "editor.dispatch", "arguments": { "api": api::HEADLESS_SNAPSHOT }
            }),
        )
        .await;
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let value: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["value"]["freshConnection"], true);
}

#[tokio::test]
async fn timed_out_edits_release_the_connection_without_replay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let (received, shell) = stalled_editor(&path);
    let (mut client, _) = McpClient::connect(ShellProxy::new(path)).await;
    client
        .send(&send_tool(100, api::WORLD_WORLD_NODES_CREATE_NODE))
        .await;
    timeout(REPLY_TIMEOUT, received).await.unwrap().unwrap();
    let ping = client.request("ping", Value::Null).await;
    assert_eq!(ping["result"], json!({}));
    tokio::time::pause();
    tokio::time::advance(crate::server::REQUEST_TIMEOUT).await;
    tokio::time::resume();
    let reply = client.receive().await;
    assert_eq!(reply["id"], 100);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("timed out"));
    assert_recovered(&mut client).await;
    client.shutdown().await;
    timeout(REPLY_TIMEOUT, shell).await.unwrap().unwrap();
}

#[tokio::test]
async fn cancellation_drops_inflight_and_queued_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let (received, shell) = stalled_editor(&path);
    let (mut client, _) = McpClient::connect(ShellProxy::new(path)).await;
    client
        .send(&send_tool(100, api::WORLD_WORLD_NODES_CREATE_NODE))
        .await;
    timeout(REPLY_TIMEOUT, received).await.unwrap().unwrap();
    client.send(&send_tool(101, api::WORLD_SELECTION_SET)).await;
    client.send(&cancel_tool(101)).await;
    client.send(&cancel_tool(100)).await;
    assert_recovered(&mut client).await;
    client.shutdown().await;
    timeout(REPLY_TIMEOUT, shell).await.unwrap().unwrap();
}

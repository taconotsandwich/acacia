mod support;

use acacia_editor_protocol::routes::api;
use rmcp::model::{CallToolRequestParams, ClientInfo, ProtocolVersion};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{ClientLifecycleMode, ClientServiceExt};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UnixListener};
use tokio::time::timeout;

use support::{tool_value, EditorSocket, McpProcess, StdioClient, DEADLINE, PNG};

#[tokio::test]
async fn stdio_process_forwards_tools_recovers_after_restart_and_exits_on_eof() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let editor = EditorSocket::start(&path);
    let mut client = StdioClient::connect(&path).await;
    let listed = client.request("tools/list", json!({})).await;
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 7);
    let arguments = json!({ "node": "node-42" });
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "editor.dispatch",
                "arguments": { "api": api::WORLD_SELECTION_SET, "arguments": arguments }
            }),
        )
        .await;
    let value = tool_value(&reply["result"]);
    assert_eq!(
        value["request"],
        json!({ "api": api::WORLD_SELECTION_SET, "arguments": arguments })
    );
    let frame = client
        .request(
            "tools/call",
            json!({
                "name": "editor.viewport.render_frame", "arguments": { "width": 1, "height": 1 }
            }),
        )
        .await;
    let content = frame["result"]["content"].as_array().unwrap();
    assert_eq!(
        content[0],
        json!({ "type": "image", "mimeType": "image/png", "data": PNG })
    );
    assert!(!content[1]["text"].as_str().unwrap().contains(PNG));
    drop(editor);
    std::fs::remove_file(&path).unwrap();
    let restarted = EditorSocket::start(&path);
    let reply = client
        .request("tools/call", json!({ "name": "editor.describe" }))
        .await;
    assert_eq!(
        tool_value(&reply["result"])["request"]["api"],
        api::HEADLESS_DESCRIBE_ROUTES
    );
    assert_eq!(restarted.connection_count(), 1);
    client.shutdown().await;
}

#[tokio::test]
async fn stdio_process_reports_missing_editor_as_a_tool_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = StdioClient::connect(&dir.path().join("missing.sock")).await;
    let reply = client
        .request("tools/call", json!({ "name": "editor.describe" }))
        .await;
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(reply["result"]["isError"], true);
    assert!(reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("cannot connect"));
    client.shutdown().await;
}

#[tokio::test]
async fn stdio_process_exits_and_closes_a_stalled_editor_connection_on_eof() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let mut client = StdioClient::connect(&path).await;
    client
        .send(json!({
            "jsonrpc": "2.0", "id": 100, "method": "tools/call",
            "params": { "name": "editor.select", "arguments": { "node": "n1" } }
        }))
        .await;
    let (connection, _) = timeout(DEADLINE, listener.accept()).await.unwrap().unwrap();
    let mut connection = BufReader::new(connection);
    let mut line = String::new();
    timeout(DEADLINE, connection.read_line(&mut line))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["api"],
        api::WORLD_SELECTION_SET
    );
    client.shutdown().await;
    line.clear();
    assert_eq!(
        timeout(DEADLINE, connection.read_line(&mut line))
            .await
            .unwrap()
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn http_process_serves_concurrent_sessions_against_one_editor() {
    for (version, lifecycle) in [
        (
            ProtocolVersion::V_2025_06_18,
            ClientLifecycleMode::Initialize,
        ),
        (
            ProtocolVersion::V_2026_07_28,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        ),
    ] {
        assert_http_clients_share_the_editor(version, lifecycle).await;
    }
}

async fn assert_http_clients_share_the_editor(
    version: ProtocolVersion,
    lifecycle: ClientLifecycleMode,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let editor = EditorSocket::start(&path);
    let (process, uri) = McpProcess::http(&path).await;
    let first = timeout(
        DEADLINE,
        ClientInfo::default()
            .with_protocol_version(version.clone())
            .serve_with_lifecycle(
                StreamableHttpClientTransport::from_uri(uri.clone()),
                lifecycle.clone(),
            ),
    )
    .await
    .unwrap()
    .unwrap();
    let second = timeout(
        DEADLINE,
        ClientInfo::default()
            .with_protocol_version(version.clone())
            .serve_with_lifecycle(StreamableHttpClientTransport::from_uri(uri), lifecycle),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(first.peer_info().unwrap().protocol_version, version);
    assert_eq!(second.peer_info().unwrap().protocol_version, version);
    let request = |marker| {
        CallToolRequestParams::new("editor.dispatch").with_arguments(
            json!({ "api": api::HEADLESS_SNAPSHOT, "arguments": { "marker": marker } })
                .as_object()
                .unwrap()
                .clone(),
        )
    };
    let (left, right) = timeout(DEADLINE, async {
        tokio::join!(
            first.call_tool(request("first")),
            second.call_tool(request("second"))
        )
    })
    .await
    .expect("concurrent HTTP sessions must both reach the editor");
    for (response, marker) in [(left, "first"), (right, "second")] {
        let value = tool_value(&serde_json::to_value(response.unwrap()).unwrap());
        assert_eq!(value["request"]["arguments"]["marker"], marker);
    }
    // Each call in flight holds a connection of its own; two calls never need
    // more than two.
    assert!(
        (1..=2).contains(&editor.connection_count()),
        "{} connections",
        editor.connection_count()
    );
    timeout(DEADLINE, first.cancel()).await.unwrap().unwrap();
    timeout(DEADLINE, second.cancel()).await.unwrap().unwrap();
    process.stop().await;
}

#[tokio::test]
async fn http_process_rejects_an_untrusted_host_header() {
    let dir = tempfile::tempdir().unwrap();
    let (process, uri) = McpProcess::http(&dir.path().join("unused.sock")).await;
    let address = uri
        .strip_prefix("http://")
        .unwrap()
        .strip_suffix("/mcp")
        .unwrap();
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(b"GET /mcp HTTP/1.1\r\nHost: untrusted.invalid\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut response = String::new();
    timeout(DEADLINE, connection.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    process.stop().await;
}

#[tokio::test]
async fn http_process_validates_browser_origins_and_accepts_native_clients() {
    let dir = tempfile::tempdir().unwrap();
    let (process, uri) = McpProcess::http(&dir.path().join("unused.sock")).await;
    let address = uri
        .strip_prefix("http://")
        .unwrap()
        .strip_suffix("/mcp")
        .unwrap();
    let origin = format!("http://{address}");
    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "origin-test", "version": "0" }
        }
    })
    .to_string();
    for (origin, status) in [
        (Some("https://untrusted.invalid"), "403"),
        (Some("null"), "403"),
        (Some("http://127.0.0.1:0"), "403"),
        (Some(origin.as_str()), "200"),
        (None, "200"),
    ] {
        let response = timeout(DEADLINE, async {
            let mut connection = TcpStream::connect(address).await.unwrap();
            let origin = origin
                .map(|value| format!("Origin: {value}\r\n"))
                .unwrap_or_default();
            let request = format!(
                "POST /mcp HTTP/1.1\r\nHost: {address}\r\n{origin}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            connection.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            BufReader::new(connection).read_line(&mut response).await.unwrap();
            response
        })
        .await
        .unwrap();
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{origin:?}: {response}"
        );
    }
    process.stop().await;
}

#[tokio::test]
async fn process_rejects_unknown_options_without_starting_a_transport() {
    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start(&dir.path().join("unused.sock"), &["--unknown"]);
    let status = timeout(DEADLINE, process.child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(!status.success());
    let mut stderr = String::new();
    process
        .child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .await
        .unwrap();
    assert!(stderr.contains("unknown argument '--unknown'"), "{stderr}");
}

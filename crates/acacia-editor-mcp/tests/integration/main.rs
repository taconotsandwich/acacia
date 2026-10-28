mod support;

use acacia_editor_protocol::routes::api;
use rmcp::model::{CallToolRequestParams, ClientConfig, ProtocolVersion};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{ClientLifecycleMode, ClientServiceExt};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UnixListener};
use tokio::time::timeout;

use support::{DEADLINE, EditorSocket, McpProcess, PNG, StdioClient, tool_value};

#[tokio::test]
async fn a_new_mcp_connection_observes_retained_job_results_images_and_failures() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let _editor = EditorSocket::start(&path);
    let mut client = StdioClient::connect(&path).await;
    let submitted = client
        .request(
            "tools/call",
            json!({"name":"editor.run","arguments":{"operation":"fixture.async"}}),
        )
        .await;
    assert_eq!(tool_value(&submitted["result"])["status"], "queued");
    let id = tool_value(&submitted["result"])["jobId"].clone();
    client.shutdown().await;
    let mut client = StdioClient::connect(&path).await;
    let completed = client
        .request(
            "tools/call",
            json!({"name":"editor.observe","arguments":{"jobId":id,"waitMs":1000}}),
        )
        .await;
    assert_eq!(
        tool_value(&completed["result"])["job"]["status"],
        "succeeded"
    );
    assert_eq!(completed["result"]["content"][0]["data"], PNG);
    let failed = client
        .request(
            "tools/call",
            json!({"name":"editor.observe","arguments":{"jobId":"fixture:failed"}}),
        )
        .await;
    assert_eq!(failed["result"]["isError"], true);
    let failure: serde_json::Value =
        serde_json::from_str(failed["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(failure["job"]["result"]["error"]["code"], "fixture");
    client.shutdown().await;
}

#[tokio::test]
async fn a_job_that_did_not_succeed_is_an_error_however_it_ended() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let _editor = EditorSocket::start(&path);
    let mut client = StdioClient::connect(&path).await;
    for status in ["failed", "cancelled", "abandoned", "interrupted"] {
        let ended = client
            .request(
                "tools/call",
                json!({"name":"editor.observe","arguments":{"jobId":format!("fixture:{status}")}}),
            )
            .await;
        assert_eq!(ended["result"]["isError"], true, "{status}");
    }
    client.shutdown().await;
}

#[tokio::test]
async fn stdio_process_forwards_tools_rejects_restarted_session_and_exits_on_eof() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let editor = EditorSocket::start(&path);
    let mut client = StdioClient::connect(&path).await;
    let listed = client.request("tools/list", json!({})).await;
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 3);
    let arguments = json!({ "node": "node-42" });
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "editor.run",
                "arguments": { "operation": api::WORLD_SELECTION_SET, "args": arguments }
            }),
        )
        .await;
    let value = tool_value(&reply["result"]);
    assert_eq!(value["request"]["api"], "agentic.run");
    assert_eq!(
        value["request"]["arguments"],
        json!({"operation":api::WORLD_SELECTION_SET,"args":arguments})
    );
    assert_eq!(value["request"]["target"]["mode"], "live");
    assert!(value["request"]["target"]["session"]
        .as_str()
        .is_some_and(|id| !id.is_empty()));
    let frame = client
        .request(
            "tools/call",
            json!({
                "name": "editor.run", "arguments": {"operation":api::VIEWPORT_RENDER_FRAME,"args":{ "width": 1, "height": 1 }}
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
        .request("tools/call", json!({ "name": "editor.list" }))
        .await;
    assert_eq!(reply["result"]["isError"], true);
    assert!(reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("session changed"));
    assert!(restarted.connection_count() > 0);
    client.shutdown().await;
}

#[tokio::test]
async fn stdio_process_reports_missing_editor_as_a_tool_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = StdioClient::connect(&dir.path().join("missing.sock")).await;
    let reply = client
        .request("tools/call", json!({ "name": "editor.list" }))
        .await;
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("cannot connect")
    );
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
            "params": { "name": "editor.run", "arguments": {"operation": "fixture.edit", "args": { "node": "n1" }} }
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
        "agentic.session"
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
async fn http_process_serves_concurrent_sessions_on_independent_connections() {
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
        ClientConfig::default()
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
        ClientConfig::default()
            .with_protocol_version(version.clone())
            .serve_with_lifecycle(StreamableHttpClientTransport::from_uri(uri), lifecycle),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(first.peer_info().unwrap().protocol_version, version);
    assert_eq!(second.peer_info().unwrap().protocol_version, version);
    let request = |marker| {
        CallToolRequestParams::new("editor.run").with_arguments(
            json!({ "operation": api::HEADLESS_SNAPSHOT, "args": { "marker": marker } })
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
        assert_eq!(value["request"]["arguments"]["args"]["marker"], marker);
        assert!(value["connection"].as_u64().unwrap() >= 1);
    }
    assert!(editor.connection_count() >= 2);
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

/// Read what an HTTP process announces on stderr: the address it serves and,
/// when it wrote one, the file holding its bearer token.
async fn http_announcement(process: &mut McpProcess) -> (String, Option<std::path::PathBuf>) {
    let mut stderr = BufReader::new(process.child.stderr.take().unwrap());
    let mut token_path = None;
    loop {
        let mut line = String::new();
        timeout(DEADLINE, stderr.read_line(&mut line))
            .await
            .expect("HTTP process did not announce itself")
            .unwrap();
        let line = line.trim();
        if let Some((_, path)) = line.split_once("the token is in ") {
            token_path = Some(std::path::PathBuf::from(path));
        } else if let Some(uri) = line.strip_prefix("acacia-editor-mcp: serving MCP on ") {
            return (uri.to_owned(), token_path);
        } else {
            panic!("unexpected HTTP startup output: {line}");
        }
    }
}

/// The status line of an `initialize` POST to `address`.
async fn initialize_status_line(address: &str, authorization: Option<&str>) -> String {
    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "token-test", "version": "0" }
        }
    })
    .to_string();
    timeout(DEADLINE, async {
        let mut connection = TcpStream::connect(address).await.unwrap();
        let authorization = authorization
            .map(|value| format!("Authorization: {value}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\n{authorization}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        connection.write_all(request.as_bytes()).await.unwrap();
        let mut status = String::new();
        BufReader::new(connection)
            .read_line(&mut status)
            .await
            .unwrap();
        status
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn http_process_off_loopback_requires_the_token_it_wrote() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start(&dir.path().join("unused.sock"), &["--http=0.0.0.0:0"]);
    let (uri, token_path) = http_announcement(&mut process).await;
    let token_path = token_path.expect("an off-loopback listener writes a token file");
    let mode = std::fs::metadata(&token_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "the token file must be readable by its user alone"
    );
    let token = std::fs::read_to_string(&token_path).unwrap();
    let port = uri
        .strip_prefix("http://0.0.0.0:")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap_or_else(|| panic!("unexpected address {uri}"));
    let address = format!("127.0.0.1:{port}");

    for (authorization, status) in [
        (None, "401"),
        (Some("Bearer wrong-token".to_owned()), "401"),
        (Some(token.clone()), "401"),
        (Some(format!("Bearer {token}")), "200"),
    ] {
        let response = initialize_status_line(&address, authorization.as_deref()).await;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{authorization:?}: {response}"
        );
    }
    process.stop().await;
    std::fs::remove_file(token_path).unwrap();
}

#[tokio::test]
async fn http_process_with_a_supplied_token_requires_it_on_loopback_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start_with_token(
        &dir.path().join("unused.sock"),
        &["--http=127.0.0.1:0"],
        Some("supplied-secret"),
    );
    let (uri, token_path) = http_announcement(&mut process).await;
    assert_eq!(token_path, None, "a supplied token is never written out");
    let address = uri
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();

    assert!(
        initialize_status_line(&address, None)
            .await
            .starts_with("HTTP/1.1 401")
    );
    assert!(
        initialize_status_line(&address, Some("Bearer supplied-secret"))
            .await
            .starts_with("HTTP/1.1 200")
    );
    process.stop().await;
}

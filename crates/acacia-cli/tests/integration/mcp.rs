//! `acacia mcp` as a client sees it: one process per server, over stdio and
//! HTTP, in front of a stand-in for an editor's control socket.

mod http_access;
pub mod support;

use acacia_editor_protocol::editor_lock::{EditorEndpoint, EditorPresence, HostMode, record_path};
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
            json!({"name":"run","arguments":{"operation":"fixture.async"}}),
        )
        .await;
    assert_eq!(tool_value(&submitted["result"])["status"], "queued");
    let id = tool_value(&submitted["result"])["jobId"].clone();
    client.shutdown().await;
    let mut client = StdioClient::connect(&path).await;
    let completed = client
        .request(
            "tools/call",
            json!({"name":"observe","arguments":{"jobId":id,"waitMs":1000}}),
        )
        .await;
    assert_eq!(tool_value(&completed["result"])["job"]["status"], "succeeded");
    assert_eq!(completed["result"]["content"][0]["data"], PNG);
    let failed = client
        .request(
            "tools/call",
            json!({"name":"observe","arguments":{"jobId":"fixture:failed"}}),
        )
        .await;
    assert_eq!(failed["result"]["isError"], true);
    let failure: serde_json::Value =
        serde_json::from_str(failed["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(failure["job"]["result"]["error"]["code"], "fixture");
    client.shutdown().await;
}

/// The lock says whether an editor is open: the record a killed one leaves
/// behind names a socket nobody should be sent to.
#[tokio::test]
async fn the_open_editor_is_reached_from_its_project_alone() {
    for mode in [HostMode::Live, HostMode::Headless] {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let start = || {
            let mut command = McpProcess::command();
            command.arg("--project").arg(project);
            McpProcess {
                child: command.spawn().unwrap(),
            }
        };
        let socket = project.join("editor.sock");
        let _editor = EditorSocket::start_on_project(&socket, project);
        let presence = EditorPresence::open(project, mode).unwrap();
        presence
            .answer_on(Some(EditorEndpoint {
                session: "open".into(),
                socket,
            }))
            .unwrap();
        let mut client = StdioClient::over(start()).await;
        let listed = client
            .request("tools/call", json!({"name": "list", "arguments": {}}))
            .await;
        assert_eq!(tool_value(&listed["result"])["request"]["api"], api::AGENTIC_LIST);
        client.shutdown().await;

        let record = std::fs::read(record_path(project)).unwrap();
        drop(presence);
        std::fs::write(record_path(project), record).unwrap();
        let refused = timeout(DEADLINE, start().child.wait_with_output())
            .await
            .expect("MCP process waits for an editor that is gone")
            .unwrap();
        assert!(!refused.status.success());
        let stderr = String::from_utf8(refused.stderr).unwrap();
        assert!(stderr.contains("No editor has project"), "{stderr}");
    }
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
                json!({"name":"observe","arguments":{"jobId":format!("fixture:{status}")}}),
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
    let tools = client.request("tools/list", json!({})).await["result"]["tools"].take();
    let names: Vec<_> = tools.as_array().unwrap().iter().map(|tool| &tool["name"]).collect();
    assert_eq!(names, ["list", "run", "observe"]);
    let arguments = json!({ "node": "node-42" });
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "run",
                "arguments": { "operation": api::EDITOR_SESSION_SELECTION_SET, "args": arguments }
            }),
        )
        .await;
    let value = tool_value(&reply["result"]);
    assert_eq!(value["request"]["api"], "run");
    assert_eq!(
        value["request"]["arguments"],
        json!({"operation":api::EDITOR_SESSION_SELECTION_SET,"args":arguments,"caller":"agent"})
    );
    assert!(
        value["request"]["target"]["session"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    let frame = client
        .request(
            "tools/call",
            json!({
                "name": "run",
                "arguments": {
                    "operation": api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME,
                    "args": { "width": 1, "height": 1 }
                }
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
    let reply = client.request("tools/call", json!({ "name": "list" })).await;
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("session changed")
    );
    assert!(restarted.connection_count() > 0);
    client.shutdown().await;
}

#[tokio::test]
async fn stdio_process_reports_missing_editor_as_a_tool_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = StdioClient::connect(&dir.path().join("missing.sock")).await;
    let reply = client.request("tools/call", json!({ "name": "list" })).await;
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
            "params": { "name": "run", "arguments": {"operation": "fixture.edit", "args": { "node": "n1" }} }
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
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["arguments"]["operation"],
        api::EDITOR_SESSION_STATUS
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
        (ProtocolVersion::V_2025_06_18, ClientLifecycleMode::Initialize),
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

async fn assert_http_clients_share_the_editor(version: ProtocolVersion, lifecycle: ClientLifecycleMode) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let editor = EditorSocket::start(&path);
    let (process, uri) = McpProcess::http(&path).await;
    let first = timeout(
        DEADLINE,
        ClientConfig::default()
            .with_protocol_version(version.clone())
            .serve_with_lifecycle(StreamableHttpClientTransport::from_uri(uri.clone()), lifecycle.clone()),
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
        CallToolRequestParams::new("run").with_arguments(
            json!({ "operation": api::EDITOR_SESSION_SNAPSHOT, "args": { "marker": marker } })
                .as_object()
                .unwrap()
                .clone(),
        )
    };
    let (left, right) = timeout(DEADLINE, async {
        tokio::join!(first.call_tool(request("first")), second.call_tool(request("second")))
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
    let address = uri.strip_prefix("http://").unwrap().strip_suffix("/mcp").unwrap();
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(
            b"GET /mcp HTTP/1.1\r\nHost: untrusted.invalid\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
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
    let address = uri.strip_prefix("http://").unwrap().strip_suffix("/mcp").unwrap();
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
    let status = timeout(DEADLINE, process.child.wait()).await.unwrap().unwrap();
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
    assert!(stderr.contains("unexpected argument '--unknown'"), "{stderr}");
}

#[tokio::test]
async fn trace_out_records_mcp_call_tool_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let trace_path = dir.path().join("mcp.trace.json");
    let _editor = EditorSocket::start(&path);
    let mut client = StdioClient::connect_with_options(&path, &["--trace-out", trace_path.to_str().unwrap()]).await;
    let listed = client
        .request("tools/call", json!({"name": "list", "arguments": {}}))
        .await;
    assert_eq!(listed["result"]["isError"], false);
    client.shutdown().await;

    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&trace_path).unwrap()).unwrap();
    let events = doc["traceEvents"].as_array().unwrap();
    assert!(
        events
            .iter()
            .any(|event| event["name"] == "mcp_call_tool" && event["args"]["tool"] == "list"),
        "{events:?}"
    );
}

#[tokio::test]
async fn rust_log_writes_to_stderr_without_corrupting_mcp_stdio() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let _editor = EditorSocket::start(&path);

    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_acacia"))
        .args(["mcp", "--socket"])
        .arg(&path)
        .env("RUST_LOG", "info")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut stderr = child.stderr.take().unwrap();

    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "logging-test", "version": "0.1" }
        }
    });
    stdin.write_all(format!("{init}\n").as_bytes()).await.unwrap();
    stdin.flush().await.unwrap();
    let mut line = String::new();
    let read = timeout(DEADLINE, stdout.read_line(&mut line)).await.unwrap().unwrap();
    assert!(read > 0, "MCP server closed stdout before answering initialize");
    let reply: serde_json::Value = serde_json::from_str(&line).expect("stdout must stay valid JSON-RPC");
    assert_eq!(reply["id"], 1, "{reply}");
    drop(stdin);

    let status = timeout(DEADLINE, child.wait()).await.unwrap().unwrap();
    assert!(status.success(), "{status}");
    let mut stderr_text = String::new();
    stderr.read_to_string(&mut stderr_text).await.unwrap();
    assert!(
        stderr_text.contains("mcp startup resolving target"),
        "expected info log on stderr under RUST_LOG=info: {stderr_text}"
    );
}

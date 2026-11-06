//! The stdio surface, exercised in memory: the handler is served on one end of
//! a duplex pipe and each test is a raw JSON-RPC line client on the other, so
//! what gets asserted is the wire the SDK actually produces.

use super::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::time::Duration;

use acacia_editor_protocol::routes::api;
use rmcp::ServerHandler;
use rmcp::model::ProtocolVersion;
use rmcp::service::QuitReason;
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncWriteExt, BufReader as AsyncBufReader, DuplexStream, ReadHalf, WriteHalf,
};
use tokio::task::JoinHandle;
use tokio::time::timeout;

mod agent_tasks;
mod options;
mod requests;
mod world_authoring;

const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// The client half of an in-memory stdio session with [`EditorMcpServer`].
/// `connect` runs the `initialize` handshake and sends
/// `notifications/initialized`, the way a real client would, and hands back
/// the `initialize` response for inspection.
struct McpClient {
    reader: AsyncBufReader<ReadHalf<DuplexStream>>,
    writer: WriteHalf<DuplexStream>,
    next_id: u64,
    server: JoinHandle<Result<QuitReason, String>>,
}

impl McpClient {
    async fn connect(proxy: ShellProxy) -> (Self, Value) {
        let version = ProtocolVersion::V_2025_06_18;
        Self::connect_with(proxy, version.as_str()).await
    }

    /// [`McpClient::connect`] naming the protocol version the client asks for,
    /// for the tests that are about the handshake itself.
    async fn connect_with(proxy: ShellProxy, protocol_version: &str) -> (Self, Value) {
        let (server_end, client_end) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            let running = EditorMcpServer::new(proxy)
                .serve(server_end)
                .await
                .map_err(|err| err.to_string())?;
            running.waiting().await.map_err(|err| err.to_string())
        });
        let (reader, writer) = tokio::io::split(client_end);
        let mut client = Self {
            reader: AsyncBufReader::new(reader),
            writer,
            next_id: 0,
            server,
        };
        let initialize = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": protocol_version,
                    "capabilities": {},
                    "clientInfo": { "name": "acacia-editor-mcp tests", "version": "0" }
                }),
            )
            .await;
        client.notify("notifications/initialized").await;
        (client, initialize)
    }

    /// Send one request (without a `params` member when `params` is null) and
    /// return the whole response envelope, having checked the id round-tripped.
    async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if !params.is_null() {
            message["params"] = params;
        }
        self.send(&message).await;
        let response = self.receive().await;
        assert_eq!(
            response["id"],
            json!(id),
            "response to {method}: {response}"
        );
        response
    }

    async fn notify(&mut self, method: &str) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method }))
            .await;
    }

    async fn send(&mut self, message: &Value) {
        let mut line = message.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    async fn receive(&mut self) -> Value {
        let mut line = String::new();
        let read = timeout(REPLY_TIMEOUT, self.reader.read_line(&mut line))
            .await
            .expect("no response line within the timeout")
            .unwrap();
        assert!(read > 0, "the server closed the transport");
        serde_json::from_str(line.trim()).unwrap()
    }

    /// Hang up the way a stdio client does -- by closing its end -- and wait
    /// for the server to stop on its own.
    async fn shutdown(self) {
        let Self {
            reader,
            writer,
            server,
            ..
        } = self;
        drop(reader);
        drop(writer);
        let reason = timeout(REPLY_TIMEOUT, server)
            .await
            .expect("the server did not stop after the client hung up")
            .expect("the server task panicked")
            .expect("the server failed");
        assert!(matches!(reason, QuitReason::Closed), "{reason:?}");
    }
}

/// A stand-in for the editor's control socket: it accepts one connection and
/// answers every request line with `handle(line)` until the client hangs up.
/// The handler is built on the serving thread so it may own editor state.
fn stub_editor_socket<H>(
    socket: &Path,
    handler: impl FnOnce() -> H + Send + 'static,
) -> std::thread::JoinHandle<()>
where
    H: FnMut(&str) -> String,
{
    stub_editor_socket_for(socket, handler, usize::MAX)
}

/// [`stub_editor_socket`] that hangs up after `requests` lines instead of
/// waiting for the client -- a shell that exits mid-session, seen from the
/// socket. Joining the returned handle is then proof the shell is gone; the
/// socket file outlives it and has to be removed before rebinding the path.
fn stub_editor_socket_for<H>(
    socket: &Path,
    handler: impl FnOnce() -> H + Send + 'static,
    requests: usize,
) -> std::thread::JoinHandle<()>
where
    H: FnMut(&str) -> String,
{
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        let mut handle = handler();
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        for _ in 0..requests {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 {
                break;
            }
            let reply = handle(line.trim());
            writeln!(writer, "{reply}").unwrap();
            writer.flush().unwrap();
        }
    })
}

/// A success envelope in the editor session wire shape.
fn success_reply(value: Value) -> String {
    json!({ "value": value, "error": Value::Null, "message": "", "refreshHints": [] }).to_string()
}

fn unused_proxy() -> ShellProxy {
    ShellProxy::new(PathBuf::from("/unused.sock"))
}

/// The seven tools `tools/list` advertises, in order. Naming them here is what
/// makes the assertion one about the surface an agent is given, rather than one
/// about whatever [`crate::tools::tool_list`] happens to hold.
const ADVERTISED_TOOLS: [&str; 7] = [
    "editor.dispatch",
    "editor.describe",
    "editor.viewport.render_frame",
    "editor.game_view.render_frame",
    "editor.game_view.play",
    "editor.select",
    "editor.set_property",
];

/// The handshake as a client sees it: a protocol revision this server serves is
/// echoed back rather than replaced, the capabilities on the wire are the
/// handler's own, and `tools/list` then advertises the seven tools with the
/// schemas the route registry generates.
#[tokio::test]
async fn initialize_echoes_protocol_version_and_advertises_tools() {
    let advertised = EditorMcpServer::new(unused_proxy()).get_info().capabilities;
    let served = [ProtocolVersion::V_2024_11_05, ProtocolVersion::V_2025_06_18];
    for version in &served {
        let requested = version.as_str();
        let (mut client, initialize) = McpClient::connect_with(unused_proxy(), requested).await;
        assert!(initialize.get("error").is_none(), "{initialize}");
        let result = &initialize["result"];
        assert_eq!(result["protocolVersion"], requested, "{result}");
        assert_eq!(result["serverInfo"]["name"], "acacia-editor-mcp");
        assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            result["capabilities"],
            serde_json::to_value(&advertised).unwrap(),
            "{result}"
        );
        assert!(result["capabilities"]["tools"].is_object(), "{result}");

        let response = client.request("tools/list", Value::Null).await;
        let listed = &response["result"]["tools"];
        let names: Vec<&str> = listed
            .as_array()
            .unwrap_or_else(|| panic!("tools/list returned no array: {response}"))
            .iter()
            .map(|tool| {
                tool["name"]
                    .as_str()
                    .unwrap_or_else(|| panic!("an advertised tool has no name: {tool}"))
            })
            .collect();
        assert_eq!(names, ADVERTISED_TOOLS, "{listed}");
        // The wire schemas must match the published SDK tool definitions.
        assert_eq!(
            listed,
            &serde_json::to_value(crate::tools::tool_list()).unwrap()
        );
        client.shutdown().await;
    }
}

/// The half of the handshake the hand-rolled server could not do: a revision
/// this SDK cannot serve over `initialize` is answered with the newest one it
/// can instead of echoed back, so a client naming something unserved still
/// learns which revision it ends up speaking.
#[tokio::test]
async fn an_unserved_protocol_version_falls_back_to_the_newest_handshake_version() {
    let handshake_version = ProtocolVersion::LATEST_WITH_INITIALIZE;
    let server = EditorMcpServer::new(unused_proxy());
    let advertised = server.get_info().protocol_version;
    assert_eq!(advertised, handshake_version);
    assert!(
        server
            .supported_protocol_versions()
            .contains(&ProtocolVersion::V_2026_07_28)
    );
    // The revision that replaced the handshake with per-request metadata, and
    // one no SDK will ever know.
    let post_handshake = ProtocolVersion::V_2026_07_28;
    for requested in [post_handshake.as_str(), "1999-01-01"] {
        let (client, initialize) = McpClient::connect_with(unused_proxy(), requested).await;
        assert!(initialize.get("error").is_none(), "{initialize}");
        let negotiated = &initialize["result"]["protocolVersion"];
        assert_eq!(negotiated, advertised.as_str(), "asking for {requested}");
        assert_ne!(negotiated, requested, "asking for {requested}");
        client.shutdown().await;
    }
}

#[tokio::test]
async fn notifications_get_no_response() {
    let (mut client, _) = McpClient::connect(unused_proxy()).await;
    client.notify("notifications/initialized").await;
    // The next line on the wire answers the ping, so the notification got none.
    let pong = client.request("ping", Value::Null).await;
    assert_eq!(pong["result"], json!({}));
    client.shutdown().await;
}

#[tokio::test]
async fn unknown_method_is_a_jsonrpc_error() {
    let (mut client, _) = McpClient::connect(unused_proxy()).await;
    let response = client.request("frobnicate", Value::Null).await;
    assert_eq!(response["error"]["code"], -32601, "{response}");
    assert!(response.get("result").is_none());
    client.shutdown().await;
}

#[tokio::test]
async fn tools_call_forwards_to_the_socket_and_shapes_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("stub.sock");
    let stub = stub_editor_socket(&socket, || {
        |request: &str| {
            // Echo a success envelope carrying the request's api for proof.
            let parsed: Value = serde_json::from_str(request).unwrap();
            assert_eq!(parsed.as_object().unwrap().len(), 2);
            assert!(parsed["arguments"].is_object());
            success_reply(json!({ "echoedApi": parsed["api"] }))
        }
    });
    let (mut client, _) = McpClient::connect(ShellProxy::new(socket)).await;
    let response = client
        .request(
            "tools/call",
            json!({
                "name": "editor.dispatch",
                "arguments": { "api": api::HEADLESS_SNAPSHOT }
            }),
        )
        .await;
    let result = &response["result"];
    assert_eq!(result["isError"], false, "{response}");
    assert_eq!(result["content"].as_array().map(Vec::len), Some(1));
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains(api::HEADLESS_SNAPSHOT),
        "expected the echoed api in the tool result text: {text}"
    );
    client.shutdown().await;
    stub.join().unwrap();
}

#[tokio::test]
async fn render_frame_returns_an_image_block_and_meta_without_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("stub.sock");
    let stub = stub_editor_socket(&socket, || {
        |_request: &str| {
            success_reply(json!({
                "width": 4, "height": 4, "nonBlank": true, "pngBase64": "AAAA"
            }))
        }
    });
    let (mut client, _) = McpClient::connect(ShellProxy::new(socket)).await;
    let response = client
        .request(
            "tools/call",
            json!({
                "name": "editor.viewport.render_frame",
                "arguments": { "width": 4, "height": 4 }
            }),
        )
        .await;
    let result = &response["result"];
    assert_eq!(result["isError"], false, "{response}");
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2, "{response}");
    assert_eq!(
        content[0],
        json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" })
    );
    assert_eq!(content[1]["type"], "text");
    let meta: Value = serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        meta,
        json!({
            "width": 4, "height": 4, "nonBlank": true,
            "pngBase64": "<returned as image content>"
        })
    );
    client.shutdown().await;
    stub.join().unwrap();
}

#[tokio::test]
async fn editor_failures_are_is_error_results_not_protocol_errors() {
    let (mut client, _) = McpClient::connect(unused_proxy()).await;

    let unknown = client
        .request(
            "tools/call",
            json!({ "name": "editor.nope", "arguments": {} }),
        )
        .await;
    assert!(unknown.get("error").is_none(), "{unknown}");
    assert_eq!(
        unknown["result"],
        json!({
            "content": [{ "type": "text", "text": "unknown tool 'editor.nope'" }],
            "isError": true
        })
    );

    // A tool the registry knows, with no editor to reach: still a tool result.
    let unreachable = client
        .request("tools/call", json!({ "name": "editor.describe" }))
        .await;
    assert!(unreachable.get("error").is_none(), "{unreachable}");
    assert_eq!(unreachable["result"]["isError"], true);
    let text = unreachable["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        text.contains("cannot connect to editor control socket"),
        "{text}"
    );

    client.shutdown().await;
}

//! The one test proving the three control surfaces agree: the world-authoring
//! scenario driven through MCP `tools/call`, answered by the real `ShellProxy`
//! over the real socket to the real `EditorHost`. It runs once per transport --
//! over the stdio pipe and over the streamable HTTP endpoint -- against the same
//! expectations, so the payoff transport is held to the parity the others are.

use super::*;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::routes::api;
use acacia_editor_test_support::{
    ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation, run_world_authoring,
};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

use crate::proxy::ShellProxy;

/// One transport of this binary, as the scenario drives it: a `tools/call`
/// round trip returning the response's `result` member in wire shape, then a
/// hang-up.
trait McpSurface {
    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value;
    async fn hang_up(self);
}

impl McpSurface for McpClient {
    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await;
        response["result"].clone()
    }

    async fn hang_up(self) {
        self.shutdown().await;
    }
}

/// The streamable HTTP surface: the real axum mount on a loopback port, driven
/// by the SDK's own HTTP client. Nothing here is a stand-in, so the parity
/// assertion covers the wire a remote agent would actually speak.
struct HttpSurface {
    client: RunningService<RoleClient, ()>,
    server: tokio::task::JoinHandle<()>,
}

impl HttpSurface {
    async fn connect(socket: PathBuf) -> Self {
        let listener = crate::http::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            crate::http::serve_on(listener, socket, None)
                .await
                .expect("the HTTP transport serves");
        });
        let transport = StreamableHttpClientTransport::from_uri(format!(
            "http://{address}{}",
            crate::http::MCP_PATH
        ));
        let client = ().serve(transport).await.expect("the HTTP client completes the handshake");
        Self { client, server }
    }
}

impl McpSurface for HttpSurface {
    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let mut request = CallToolRequestParams::new(name.to_string());
        if let Some(arguments) = arguments.as_object() {
            request = request.with_arguments(arguments.clone());
        }
        let result = self
            .client
            .call_tool(request)
            .await
            .expect("the HTTP tools/call round trip");
        serde_json::to_value(result).expect("a tool result serialises to its wire shape")
    }

    async fn hang_up(self) {
        self.client.cancel().await.expect("the HTTP client stops");
        self.server.abort();
    }
}

/// One MCP surface as a world-authoring driver. The driver trait is
/// synchronous, so the driver owns the runtime the server task and the client
/// share; every step blocks on one `tools/call` round trip.
struct McpWorldDriver<S> {
    runtime: tokio::runtime::Runtime,
    surface: S,
}

impl McpWorldDriver<McpClient> {
    fn stdio(socket: PathBuf) -> Self {
        // The proxy's socket is a tokio one now, so the driver's runtime needs
        // the I/O driver as well as the timer the reply timeout uses.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (surface, _initialize) = runtime.block_on(McpClient::connect(ShellProxy::new(socket)));
        Self { runtime, surface }
    }
}

impl McpWorldDriver<HttpSurface> {
    /// Multi-threaded on purpose: the scenario is synchronous, and between two
    /// of its steps the accept loop and the HTTP client's connection pool still
    /// have to run -- which a current-thread runtime only does inside
    /// `block_on`. The binary itself serves one transport and stays on the
    /// current-thread runtime.
    fn http(socket: PathBuf) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let surface = runtime.block_on(HttpSurface::connect(socket));
        Self { runtime, surface }
    }
}

impl<S: McpSurface> McpWorldDriver<S> {
    fn dispatch(&mut self, api: &str, arguments: Value) -> Result<Value, String> {
        let result = self.runtime.block_on(self.surface.call_tool(
            "editor.dispatch",
            json!({ "api": api, "arguments": arguments }),
        ));
        if result["isError"].as_bool() == Some(true) {
            return Err(result["content"][0]["text"]
                .as_str()
                .unwrap_or("MCP editor call failed")
                .to_string());
        }
        let editor_reply = result["content"][0]["text"]
            .as_str()
            .ok_or_else(|| "MCP result did not contain editor reply text".to_string())?;
        let editor_reply =
            serde_json::from_str::<Value>(editor_reply).map_err(|err| err.to_string())?;
        if editor_reply["error"].is_null() {
            Ok(editor_reply["value"].clone())
        } else {
            Err(editor_reply["error"].to_string())
        }
    }

    fn shutdown(self) {
        let Self { runtime, surface } = self;
        runtime.block_on(surface.hang_up());
    }
}

impl<S: McpSurface> WorldAuthoringDriver for McpWorldDriver<S> {
    type Error = String;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
        self.dispatch(
            api::LAUNCHER_LAUNCHER_CREATE_PROJECT,
            json!({ "path": path.display().to_string() }),
        )
        .map(|_| ())
    }

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
        self.dispatch(
            api::WORLD_WORLD_NODES_CREATE_NODE,
            json!({ "options": { "name": name, "dimension": "general" } }),
        )?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "CreateNode did not return a node id".to_string())
    }

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
        self.dispatch(api::WORLD_SELECTION_SET, json!({ "node": node_id }))
            .map(|_| ())
    }

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
        self.dispatch(
            api::WORLD_WORLD_NODES_RENAME,
            json!({ "node": node_id, "name": name }),
        )
        .map(|_| ())
    }

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
        self.dispatch(
            api::WORLD_WORLD_NODES_SET_ENABLED,
            json!({ "node": node_id, "enabled": enabled }),
        )
        .map(|_| ())
    }

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
        let node = self.dispatch(api::WORLD_WORLD_NODES_GET_NODE, json!({ "node": node_id }))?;
        Ok(ObservedNode {
            id: required_string(&node, "node")?,
            name: required_string(&node, "name")?,
            parent: node
                .get("parent")
                .and_then(Value::as_str)
                .map(str::to_string),
            enabled: node
                .get("isActive")
                .and_then(Value::as_bool)
                .ok_or_else(|| "GetNode did not return isActive".to_string())?,
        })
    }

    fn active_node(&mut self) -> Result<Option<String>, Self::Error> {
        Ok(self
            .dispatch(api::WORLD_SELECTION_ACTIVE, json!({}))?
            .as_str()
            .map(str::to_string))
    }

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
        self.dispatch(api::WORLD_SELECTION_NODES, json!({}))?
            .as_array()
            .ok_or_else(|| "Selection.Nodes did not return a list".to_string())?
            .iter()
            .map(|node| {
                node.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "Selection.Nodes contained a non-string".to_string())
            })
            .collect()
    }
}

fn required_string(value: &Value, name: &str) -> Result<String, String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("GetNode did not return {name}"))
}

/// One shell's control-socket handler, built on the serving thread: a real
/// `EditorHost` over its own `EditorSession`. Each call is a freshly started
/// shell, with the state a restarted editor would have.
fn editor_host_handler() -> impl FnMut(&str) -> String {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    move |line: &str| dispatch_session_line(&host, &mut session, line).json
}

#[test]
fn mcp_dispatch_matches_world_authoring_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("editor.sock");
    let editor = stub_editor_socket(&socket, editor_host_handler);
    let mut driver = McpWorldDriver::stdio(socket);

    let observation = run_world_authoring(&mut driver, &dir.path().join("project")).unwrap();

    assert_eq!(observation, WorldAuthoringObservation::expected());
    driver.shutdown();
    editor.join().unwrap();
}

/// The same scenario and the same expectations over the streamable HTTP
/// transport. The editor behind it is the one editor this process talks to, so
/// the HTTP session reaches it through the same single control connection the
/// stdio run uses.
#[test]
fn http_dispatch_matches_world_authoring_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("editor.sock");
    let editor = stub_editor_socket(&socket, editor_host_handler);
    let mut driver = McpWorldDriver::http(socket);

    let observation = run_world_authoring(&mut driver, &dir.path().join("project")).unwrap();

    assert_eq!(observation, WorldAuthoringObservation::expected());
    driver.shutdown();
    editor.join().unwrap();
}

/// Restarting the editor must not strand the MCP server: the first shell
/// answers one call and exits, a second one comes up on the same socket path,
/// and the next call has to land on it. That is the whole point of the proxy's
/// reconnect-once -- without it the agent would have to restart the MCP server
/// every time the editor is restarted.
#[test]
fn a_restarted_shell_is_picked_up_by_the_next_call() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("editor.sock");

    let first = stub_editor_socket_for(&socket, editor_host_handler, 1);
    let mut driver = McpWorldDriver::stdio(socket.clone());
    let before = driver
        .dispatch(api::HEADLESS_SNAPSHOT, json!({}))
        .expect("the first call reaches the first shell");
    assert!(before.is_object(), "{before}");
    // The handle only joins once the shell is gone, so the proxy now holds a
    // connection to nothing and the path is free to be bound again.
    first.join().unwrap();
    std::fs::remove_file(&socket).unwrap();

    let second = stub_editor_socket(&socket, editor_host_handler);
    let after = driver
        .dispatch(api::HEADLESS_SNAPSHOT, json!({}))
        .expect("the call after the restart must reconnect instead of failing");
    assert!(after.is_object(), "{after}");

    driver.shutdown();
    second.join().unwrap();
}

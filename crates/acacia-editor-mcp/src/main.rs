//! `acacia-editor-mcp` -- a Model Context Protocol (MCP) server that lets an agent
//! drive the RUNNING Acacia editor.
//!
//! It speaks newline-delimited JSON-RPC 2.0 over stdio to the MCP client and
//! forwards each tool call to the live editor's control socket (opened by the
//! shell with `ACACIA_EDITOR_SHELL_SERVE=<path>`). So tool calls land on the same
//! `EditorSession` the window renders -- edits repaint the window, `render_frame`
//! returns the on-screen pixels, and `play` drives the visible simulation.
//!
//! Usage: `acacia-editor-mcp --socket <path>` (or `ACACIA_EDITOR_MCP_SOCKET=<path>`).
//! The default protocol surface is hand-rolled (no MCP SDK dependency).

mod proxy;
mod tools;

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

use proxy::ShellProxy;

/// MCP protocol version this server defaults to when the client does not request
/// one. The handshake echoes the client's requested version when present.
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const DEFAULT_SOCKET: &str = "/tmp/acacia-editor.sock";

fn main() {
    let socket_path = resolve_socket_path();
    let mut proxy = ShellProxy::new(socket_path);

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(response) = handle_message(&mut proxy, line) {
            // One JSON-RPC message per line; serde_json compact output has no
            // embedded newlines, satisfying the stdio framing.
            if writeln!(stdout, "{response}").is_err() || stdout.flush().is_err() {
                break;
            }
        }
    }
}

/// Resolve the editor control socket from `--socket <path>`, else the
/// `ACACIA_EDITOR_MCP_SOCKET` env var, else a default.
fn resolve_socket_path() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => {
                if let Some(path) = args.next() {
                    return PathBuf::from(path);
                }
            }
            other => {
                if let Some(path) = other.strip_prefix("--socket=") {
                    return PathBuf::from(path);
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_MCP_SOCKET") {
        return PathBuf::from(path);
    }
    PathBuf::from(DEFAULT_SOCKET)
}

/// Handle one JSON-RPC message. Returns the response line for a request, or `None`
/// for a notification (no id) which gets no reply.
fn handle_message(proxy: &mut ShellProxy, line: &str) -> Option<String> {
    let message: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(err) => {
            return Some(rpc_error(
                Value::Null,
                -32700,
                &format!("parse error: {err}"),
            ))
        }
    };

    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");

    // Notifications carry no id and never get a response.
    if id.is_none() {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let result = match method {
        "initialize" => Ok(initialize_result(&message)),
        "tools/list" => Ok(json!({ "tools": tools::tool_list() })),
        "tools/call" => {
            let params = message.get("params");
            let name = params
                .and_then(|params| params.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let arguments = params
                .and_then(|params| params.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(tools::call_tool(proxy, name, &arguments))
        }
        "ping" => Ok(json!({})),
        other => Err(format!("method not found: {other}")),
    };

    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }).to_string(),
        Err(message) => rpc_error(id, -32601, &message),
    })
}

fn initialize_result(message: &Value) -> Value {
    let version = message
        .get("params")
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": {
            "name": "acacia-editor-mcp",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

fn rpc_error(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::path::Path;

    use acacia_editor::host::EditorHost;
    use acacia_editor::protocol::dispatch_session_line;
    use acacia_editor::session::EditorSession;
    use acacia_editor_protocol::routes::api;
    use acacia_editor_test_support::{
        run_world_authoring, ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation,
    };

    #[test]
    fn initialize_echoes_protocol_version_and_advertises_tools() {
        let mut proxy = ShellProxy::new(PathBuf::from("/unused.sock"));
        let response = handle_message(
            &mut proxy,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(value["result"]["serverInfo"]["name"], "acacia-editor-mcp");
        assert!(value["result"]["capabilities"]["tools"].is_object());

        let list = handle_message(
            &mut proxy,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        )
        .unwrap();
        let list: Value = serde_json::from_str(&list).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 7);
    }

    #[test]
    fn notifications_get_no_response() {
        let mut proxy = ShellProxy::new(PathBuf::from("/unused.sock"));
        assert!(handle_message(
            &mut proxy,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .is_none());
    }

    #[test]
    fn unknown_method_is_a_jsonrpc_error() {
        let mut proxy = ShellProxy::new(PathBuf::from("/unused.sock"));
        let response = handle_message(
            &mut proxy,
            r#"{"jsonrpc":"2.0","id":7,"method":"frobnicate"}"#,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["error"]["code"], -32601);
    }

    #[test]
    fn tools_call_forwards_to_the_socket_and_shapes_the_result() {
        // Stand up a stub editor socket that echoes a canned success reply, then
        // prove a tools/call round-trips through the proxy into MCP content.
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("stub.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            // Serve exactly one request line, then close.
            if let Ok((stream, _)) = listener.accept() {
                let mut writer = stream.try_clone().unwrap();
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                // Echo back a success envelope carrying the request's api for proof.
                let parsed: Value = serde_json::from_str(request.trim()).unwrap();
                assert_eq!(parsed.as_object().unwrap().len(), 2);
                assert!(parsed["arguments"].is_object());
                let reply = json!({
                    "value": { "echoedApi": parsed["api"] },
                    "error": Value::Null,
                    "message": "",
                    "refreshHints": ["World"]
                });
                writer.write_all(format!("{reply}\n").as_bytes()).unwrap();
                writer.flush().unwrap();
            }
        });

        let mut proxy = ShellProxy::new(socket);
        let request = json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "editor.dispatch",
                "arguments": { "api": api::HEADLESS_SNAPSHOT }
            }
        });
        let response = handle_message(&mut proxy, &request.to_string()).unwrap();
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["isError"], false);
        let text = value["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains(api::HEADLESS_SNAPSHOT),
            "expected the echoed api in the tool result text: {text}"
        );

        server.join().unwrap();
    }

    struct McpWorldDriver {
        proxy: ShellProxy,
        next_id: u64,
    }

    impl McpWorldDriver {
        fn dispatch(&mut self, api: &str, arguments: Value) -> Result<Value, String> {
            self.next_id += 1;
            let request = json!({
                "jsonrpc": "2.0",
                "id": self.next_id,
                "method": "tools/call",
                "params": {
                    "name": "editor.dispatch",
                    "arguments": {
                        "api": api,
                        "arguments": arguments,
                    }
                }
            });
            let response = handle_message(&mut self.proxy, &request.to_string())
                .ok_or_else(|| "MCP request returned no response".to_string())?;
            let response =
                serde_json::from_str::<Value>(&response).map_err(|err| err.to_string())?;
            let result = &response["result"];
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
    }

    impl WorldAuthoringDriver for McpWorldDriver {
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
            let node =
                self.dispatch(api::WORLD_WORLD_NODES_GET_NODE, json!({ "node": node_id }))?;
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

    #[test]
    fn mcp_dispatch_matches_world_authoring_semantics() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("editor.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            let host = EditorHost::new();
            let mut session = EditorSession::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let reply = dispatch_session_line(&host, &mut session, line.trim()).json;
                writeln!(writer, "{reply}").unwrap();
                writer.flush().unwrap();
            }
        });
        let mut driver = McpWorldDriver {
            proxy: ShellProxy::new(socket),
            next_id: 0,
        };

        let observation = run_world_authoring(&mut driver, &dir.path().join("project")).unwrap();

        assert_eq!(observation, WorldAuthoringObservation::expected());
        drop(driver);
        server.join().unwrap();
    }
}

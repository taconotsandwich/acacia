//! `acacia-editor-mcp` -- a Model Context Protocol (MCP) server that lets an agent
//! drive the RUNNING Acacia editor.
//!
//! It speaks newline-delimited JSON-RPC 2.0 over stdio to the MCP client and
//! forwards each tool call to the live editor's control socket (opened by the
//! shell with `ACACIA_EDITOR_SHELL_SERVE=<path>`). So tool calls land on the same
//! `EditorService` the window renders -- edits repaint the window, `render_frame`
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
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 6);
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
                "arguments": { "api": "Acacia.Editor.Headless.Snapshot" }
            }
        });
        let response = handle_message(&mut proxy, &request.to_string()).unwrap();
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["isError"], false);
        let text = value["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("Acacia.Editor.Headless.Snapshot"),
            "expected the echoed api in the tool result text: {text}"
        );

        server.join().unwrap();
    }
}

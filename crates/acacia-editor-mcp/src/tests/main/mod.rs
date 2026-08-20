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

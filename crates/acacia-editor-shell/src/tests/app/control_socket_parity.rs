use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;
use acacia_editor_test_support::{
    run_world_authoring, ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation,
};
use serde_json::{json, Value};

fn round_trip(socket: &PathBuf, request: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.write_all(format!("{request}\n").as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    reply
}

struct SocketWorldDriver {
    socket: PathBuf,
}

impl SocketWorldDriver {
    fn dispatch(&self, api: &str, arguments: Value) -> Result<Value, String> {
        let request = json!({
            "api": api,
            "arguments": arguments,
        });
        let reply = round_trip(&self.socket, &request.to_string());
        let reply = serde_json::from_str::<Value>(reply.trim()).map_err(|err| err.to_string())?;
        if reply["error"].is_null() {
            Ok(reply["value"].clone())
        } else {
            Err(reply["error"].to_string())
        }
    }
}

impl WorldAuthoringDriver for SocketWorldDriver {
    type Error = String;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
        self.dispatch(
            "Acacia.Editor.Launcher.Launcher.CreateProject",
            json!({ "path": path.display().to_string() }),
        )
        .map(|_| ())
    }

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
        self.dispatch(
            "Acacia.Editor.World.WorldNodes.CreateNode",
            json!({ "options": { "name": name, "dimension": "general" } }),
        )?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "CreateNode did not return a node id".to_string())
    }

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
        self.dispatch(
            "Acacia.Editor.World.Selection.Set",
            json!({ "node": node_id }),
        )
        .map(|_| ())
    }

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
        self.dispatch(
            "Acacia.Editor.World.WorldNodes.Rename",
            json!({ "node": node_id, "name": name }),
        )
        .map(|_| ())
    }

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
        self.dispatch(
            "Acacia.Editor.World.WorldNodes.SetEnabled",
            json!({ "node": node_id, "enabled": enabled }),
        )
        .map(|_| ())
    }

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
        let node = self.dispatch(
            "Acacia.Editor.World.WorldNodes.GetNode",
            json!({ "node": node_id }),
        )?;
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
            .dispatch("Acacia.Editor.World.Selection.Active", json!({}))?
            .as_str()
            .map(str::to_string))
    }

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
        self.dispatch("Acacia.Editor.World.Selection.Nodes", json!({}))?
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
fn control_socket_matches_world_authoring_semantics() {
    thread_local! {
        static EDITOR: RefCell<(EditorHost, EditorSession)> =
            RefCell::new((EditorHost::new(), EditorSession::new()));
    }

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("parity.sock");
    let guard = acacia_editor_host::control::spawn(socket.clone(), |line, _stop| {
        EDITOR.with(|editor| {
            let mut editor = editor.borrow_mut();
            let (host, session) = &mut *editor;
            dispatch_session_line(host, session, line).json
        })
    })
    .unwrap();
    let mut driver = SocketWorldDriver { socket };

    let observation = run_world_authoring(&mut driver, &dir.path().join("project")).unwrap();

    assert_eq!(observation, WorldAuthoringObservation::expected());
    drop(guard);
}

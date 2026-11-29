//! Agent tasks, end to end: what an agent sets out to do, driven through MCP
//! `tools/call` against a real editor host behind a real control socket, and
//! judged by what the editor holds afterwards -- reopened from disk where it
//! matters -- rather than by each call's reply.

use super::*;
use std::path::Path;

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue,
    FieldType,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;

/// The component the tasks author: one float field with a known default.
const LAMP: &str = "acacia.test.Lamp";
const BRIGHTNESS_DEFAULT: f64 = 0.75;

fn lamp_manifest(_project: &Path) -> Result<DescriptorManifest, String> {
    let mut lamp = acacia_api_desc::component_descriptor!(
        DescriptorKey::new(LAMP).unwrap(),
        "Lamp",
        "Lamp",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut brightness =
        acacia_api_desc::field_descriptor!("brightness", "Brightness", FieldType::F32);
    brightness.default_value = Some(DescriptorValue::new(BRIGHTNESS_DEFAULT));
    lamp.fields.push(brightness);
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(lamp);
    Ok(manifest)
}

/// A freshly started editor that knows the lamp component, for every project
/// it opens. `editor.run` reaches it as an `agentic.run` request; it runs the
/// operation at once and answers with the route's reply, where a real host would
/// queue the operation on its invocation runner.
fn lamp_editor() -> impl FnMut(&str) -> String {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    session.set_component_manifest_resolver(lamp_manifest);
    session.set_component_manifest(lamp_manifest(Path::new("")).unwrap());
    move |line: &str| {
        let request: Value = serde_json::from_str(line).unwrap();
        assert_eq!(request["api"], "agentic.run", "{request}");
        let run = &request["arguments"];
        let route = json!({ "api": run["operation"], "arguments": run["args"] });
        dispatch_session_line(&host, &mut session, &route.to_string()).json
    }
}

/// Serve `lamp_editor` at `socket`, one connection after another: every tool call
/// opens a connection of its own, and the editor behind them stays the same. The
/// thread outlives the test, as an idle editor would.
fn lamp_socket(socket: &Path) {
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        let mut editor = lamp_editor();
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let mut writer = stream.try_clone().unwrap();
            for line in BufReader::new(stream).lines() {
                let reply = editor(line.unwrap().trim());
                writeln!(writer, "{reply}").unwrap();
                writer.flush().unwrap();
            }
        }
    });
}

/// One `editor.run` call: the editor's value, or the failure text.
async fn call(client: &mut McpClient, api: &str, arguments: Value) -> Result<Value, String> {
    let reply = client
        .request(
            "tools/call",
            json!({
                "name": "editor.run",
                "arguments": { "operation": api, "args": arguments }
            }),
        )
        .await;
    tool_outcome(&reply["result"])
}

fn tool_outcome(result: &Value) -> Result<Value, String> {
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    if result["isError"] == true {
        return Err(text.to_owned());
    }
    serde_json::from_str(text).map_err(|err| err.to_string())
}

async fn brightness(client: &mut McpClient, node: &str) -> f64 {
    let value = call(
        client,
        api::INSPECTION_INSPECTOR_GET_VALUE,
        json!({ "node": node, "componentType": LAMP, "path": "brightness" }),
    )
    .await
    .unwrap();
    value["doubleValue"]
        .as_f64()
        .unwrap_or_else(|| panic!("brightness is not a number: {value}"))
}

async fn create_lamp(client: &mut McpClient, project: &Path) -> String {
    call(
        client,
        api::LAUNCHER_LAUNCHER_CREATE_PROJECT,
        json!({ "path": project.display().to_string() }),
    )
    .await
    .unwrap();
    let lamp = call(
        client,
        api::WORLD_WORLD_NODES_CREATE_NODE,
        json!({ "options": { "name": "Lamp", "dimension": "3d" } }),
    )
    .await
    .unwrap();
    let lamp = lamp
        .as_str()
        .expect("CreateNode returns the node id")
        .to_owned();
    call(
        client,
        api::INSPECTION_INSPECTOR_ATTACH_COMPONENT,
        json!({ "node": lamp, "componentType": LAMP }),
    )
    .await
    .unwrap();
    lamp
}

#[tokio::test]
async fn an_agent_sets_a_value_takes_it_back_and_keeps_it_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("agent-project");
    let socket = dir.path().join("editor.sock");
    lamp_socket(&socket);
    let (mut client, _) = McpClient::connect(EditorClient::new(socket)).await;

    // Learn what the property route takes before using it.
    let described = call(
        &mut client,
        api::HEADLESS_DESCRIBE_ROUTE,
        json!({ "api": api::INSPECTION_INSPECTOR_SET_VALUE }),
    )
    .await
    .unwrap();
    let arguments: Vec<&str> = described["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument["name"].as_str().unwrap())
        .collect();
    assert_eq!(arguments, ["node", "componentType", "path", "value"]);

    let lamp = create_lamp(&mut client, &project).await;
    assert_eq!(brightness(&mut client, &lamp).await, BRIGHTNESS_DEFAULT);
    call(
        &mut client,
        api::INSPECTION_INSPECTOR_SET_VALUE,
        json!({
            "node": lamp, "componentType": LAMP, "path": "brightness",
            "value": { "kind": "Double", "doubleValue": 0.25 }
        }),
    )
    .await
    .unwrap();
    assert_eq!(brightness(&mut client, &lamp).await, 0.25);

    call(&mut client, api::UNDO_EDITOR_UNDO_UNDO, json!({}))
        .await
        .unwrap();
    assert_eq!(brightness(&mut client, &lamp).await, BRIGHTNESS_DEFAULT);
    call(&mut client, api::UNDO_EDITOR_UNDO_REDO, json!({}))
        .await
        .unwrap();
    assert_eq!(brightness(&mut client, &lamp).await, 0.25);

    call(
        &mut client,
        api::EDITOR_APPLICATION_SAVE_CURRENT_WORLD,
        json!({}),
    )
    .await
    .unwrap();
    let world = call(&mut client, api::WORLD_WORLD_DOCUMENT_CURRENT, json!({}))
        .await
        .unwrap();
    let dirty = call(
        &mut client,
        api::WORLD_WORLD_DOCUMENT_IS_DIRTY,
        json!({ "id": world["id"] }),
    )
    .await
    .unwrap();
    assert_eq!(dirty, false);
    client.shutdown().await;

    // A freshly started editor opening the project finds the work.
    let socket = dir.path().join("reopened.sock");
    lamp_socket(&socket);
    let (mut client, _) = McpClient::connect(EditorClient::new(socket)).await;
    call(
        &mut client,
        api::LAUNCHER_LAUNCHER_OPEN_PROJECT,
        json!({ "path": project.display().to_string() }),
    )
    .await
    .unwrap();
    let lamp = call(
        &mut client,
        api::WORLD_WORLD_NODES_FIND_BY_NAME,
        json!({ "name": "Lamp" }),
    )
    .await
    .unwrap();
    let lamp = lamp.as_str().expect("the saved world holds the lamp");
    assert_eq!(brightness(&mut client, lamp).await, 0.25);
    client.shutdown().await;
}

#[tokio::test]
async fn an_agents_failed_calls_leave_the_world_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("agent-project");
    let socket = dir.path().join("editor.sock");
    lamp_socket(&socket);
    let (mut client, _) = McpClient::connect(EditorClient::new(socket)).await;
    let lamp = create_lamp(&mut client, &project).await;

    async fn observe(client: &mut McpClient, lamp: &str) -> (Value, Value, f64) {
        let node = call(
            client,
            api::WORLD_WORLD_NODES_GET_NODE,
            json!({ "node": lamp }),
        )
        .await
        .unwrap();
        let undo = call(client, api::UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL, json!({}))
            .await
            .unwrap();
        (node, undo, brightness(client, lamp).await)
    }
    let before = observe(&mut client, &lamp).await;

    // A mistyped route, an argument left out, a value of the wrong kind and
    // a tool that does not exist.
    assert!(
        call(
            &mut client,
            "Acacia.Editor.World.WorldNodes.Renam",
            json!({ "node": lamp })
        )
        .await
        .is_err()
    );
    assert!(
        call(
            &mut client,
            api::WORLD_WORLD_NODES_RENAME,
            json!({ "node": lamp })
        )
        .await
        .is_err()
    );
    assert!(
        call(
            &mut client,
            api::INSPECTION_INSPECTOR_SET_VALUE,
            json!({
                "node": lamp, "componentType": LAMP, "path": "brightness",
                "value": { "kind": "Double", "doubleValue": "bright" }
            })
        )
        .await
        .is_err()
    );
    let no_tool = client
        .request(
            "tools/call",
            json!({ "name": "editor.nope", "arguments": {} }),
        )
        .await;
    assert!(tool_outcome(&no_tool["result"]).is_err());

    assert_eq!(observe(&mut client, &lamp).await, before);
    // And the editor still takes the next call.
    call(
        &mut client,
        api::WORLD_WORLD_NODES_RENAME,
        json!({ "node": lamp, "name": "Desk Lamp" }),
    )
    .await
    .unwrap();
    let node = call(
        &mut client,
        api::WORLD_WORLD_NODES_GET_NODE,
        json!({ "node": lamp }),
    )
    .await
    .unwrap();
    assert_eq!(node["name"], "Desk Lamp");
    client.shutdown().await;
}

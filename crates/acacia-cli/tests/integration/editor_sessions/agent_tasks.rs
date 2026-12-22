//! Agent tasks, end to end: what an agent sets out to do, driven through
//! `acacia mcp` against a real headless session, and judged by what the session
//! holds afterwards -- reopened from disk where it matters -- rather than by
//! each call's reply.

use std::{fs, path::Path, time::Instant};

use acacia_editor_protocol::routes::{api, route_spec};
use serde_json::{Value, json};

use super::{Session, success};
use crate::mcp::support::{DEADLINE, McpProcess, StdioClient};

/// The component the tasks author, for its one float field with a known default.
const AGENT: &str = "acacia.navigation3d.NavMeshAgent3D";
const DEFAULT_SPEED: f64 = 3.5;

const WORLD_PATH: &str = "assets/worlds/main.acacia";

fn project_fixture() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'agentic-fixture'\n[engine.packages]\nenabled = ['acacia-navigation3d']\n",
    )
    .unwrap();
    fs::create_dir_all(project.path().join("assets/worlds")).unwrap();
    project
}

/// A headless session on `project`, and an agent connected to it.
async fn open(project: &Path) -> (Session<'_>, StdioClient) {
    let started = success(project, &["editor", "headless", "run", "session.start"]);
    let session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };
    let mut server = McpProcess::command();
    server.arg("--project").arg(project);
    let child = server.spawn().unwrap();
    (session, StdioClient::over(McpProcess { child }).await)
}

/// One `run` call, waited for: the operation's value, or the failure text.
async fn call(client: &mut StdioClient, operation: &str, args: Value) -> Result<Value, String> {
    let mut job = tool_outcome(client, "run", json!({ "operation": operation, "args": args })).await?;
    let started = Instant::now();
    while matches!(job["status"].as_str(), Some("queued" | "running")) {
        assert!(started.elapsed() < DEADLINE, "{operation} never finished: {job}");
        let page = json!({ "jobId": job["jobId"], "waitMs": 1000 });
        job = tool_outcome(client, "observe", page).await?["job"].take();
    }
    if job["status"] == "succeeded" {
        Ok(job["result"]["value"].take())
    } else {
        Err(job.to_string())
    }
}

async fn tool_outcome(client: &mut StdioClient, tool: &str, arguments: Value) -> Result<Value, String> {
    let reply = client
        .request("tools/call", json!({ "name": tool, "arguments": arguments }))
        .await;
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    if result["isError"] == true {
        return Err(text.to_owned());
    }
    serde_json::from_str(text).map_err(|error| format!("{error}: {reply}"))
}

async fn speed(client: &mut StdioClient, node: &str) -> f64 {
    let value = call(
        client,
        api::EDITOR_SESSION_INSPECTOR_GET_VALUE,
        json!({ "node": node, "componentType": AGENT, "path": "speed" }),
    )
    .await
    .unwrap();
    value["value"]["float"]
        .as_f64()
        .unwrap_or_else(|| panic!("speed is not a number: {value}"))
}

/// A world on disk holding one node with the navigation agent on it.
async fn create_guard(client: &mut StdioClient) -> String {
    call(
        client,
        api::EDITOR_SESSION_WORLD_DOCUMENT_NEW,
        json!({ "path": WORLD_PATH }),
    )
    .await
    .unwrap();
    let guard = call(
        client,
        api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
        json!({ "options": { "name": "Guard", "dimension": "3d" } }),
    )
    .await
    .unwrap();
    let guard = guard.as_str().expect("CreateNode returns the node id").to_owned();
    call(
        client,
        api::EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
        json!({ "node": guard, "componentType": AGENT }),
    )
    .await
    .unwrap();
    guard
}

#[tokio::test]
async fn an_agent_sets_a_value_takes_it_back_and_keeps_it_on_disk() {
    // The property route's descriptor matches the arguments used below.
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let spec = route_spec(api::EDITOR_SESSION_INSPECTOR_SET_VALUE).unwrap();
    let arguments: Vec<&str> = spec.arguments.iter().map(|argument| argument.name).collect();
    assert_eq!(arguments, ["node", "nodes", "componentType", "path", "value"]);

    let project = project_fixture();
    let (session, mut client) = open(project.path()).await;
    let guard = create_guard(&mut client).await;
    assert_eq!(speed(&mut client, &guard).await, DEFAULT_SPEED);
    call(
        &mut client,
        api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({
            "node": guard, "componentType": AGENT, "path": "speed",
            "value": { "kind": "Value", "value": { "float": 0.25 } }
        }),
    )
    .await
    .unwrap();
    assert_eq!(speed(&mut client, &guard).await, 0.25);

    call(&mut client, api::EDITOR_SESSION_UNDO_UNDO, json!({}))
        .await
        .unwrap();
    assert_eq!(speed(&mut client, &guard).await, DEFAULT_SPEED);
    call(&mut client, api::EDITOR_SESSION_UNDO_REDO, json!({}))
        .await
        .unwrap();
    assert_eq!(speed(&mut client, &guard).await, 0.25);

    call(
        &mut client,
        api::EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD,
        json!({}),
    )
    .await
    .unwrap();
    let world = call(&mut client, api::EDITOR_SESSION_WORLD_DOCUMENT_CURRENT, json!({}))
        .await
        .unwrap();
    let dirty = call(
        &mut client,
        api::EDITOR_SESSION_WORLD_DOCUMENT_IS_DIRTY,
        json!({ "id": world["id"] }),
    )
    .await
    .unwrap();
    assert_eq!(dirty, false);
    client.shutdown().await;
    drop(session);

    // A session started afresh on the project finds the work.
    let (_session, mut client) = open(project.path()).await;
    call(
        &mut client,
        api::EDITOR_SESSION_WORLD_DOCUMENT_OPEN,
        json!({ "path": WORLD_PATH }),
    )
    .await
    .unwrap();
    let guard = call(
        &mut client,
        api::EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME,
        json!({ "name": "Guard" }),
    )
    .await
    .unwrap();
    let guard = guard.as_str().expect("the saved world holds the guard");
    assert_eq!(speed(&mut client, guard).await, 0.25);
    client.shutdown().await;
}

#[tokio::test]
async fn an_agents_failed_calls_leave_the_world_as_it_was() {
    async fn observe(client: &mut StdioClient, guard: &str) -> (Value, Value, f64) {
        let node = call(
            client,
            api::EDITOR_SESSION_WORLD_NODES_GET_NODE,
            json!({ "node": guard }),
        )
        .await
        .unwrap();
        let undo = call(client, api::EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL, json!({}))
            .await
            .unwrap();
        (node, undo, speed(client, guard).await)
    }

    let project = project_fixture();
    let (_session, mut client) = open(project.path()).await;
    let guard = create_guard(&mut client).await;
    let before = observe(&mut client, &guard).await;

    let rename = api::EDITOR_SESSION_WORLD_NODES_RENAME;
    let mistyped = call(
        &mut client,
        &rename[..rename.len() - 1],
        json!({ "node": guard, "name": "Desk Guard" }),
    )
    .await;
    assert!(mistyped.is_err(), "{mistyped:?}");
    let nameless = call(&mut client, rename, json!({ "node": guard })).await;
    assert!(nameless.is_err(), "{nameless:?}");
    let wrong_kind = call(
        &mut client,
        api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({
            "node": guard, "componentType": AGENT, "path": "speed",
            "value": { "kind": "Value", "value": { "float": "fast" } }
        }),
    )
    .await;
    assert!(wrong_kind.is_err(), "{wrong_kind:?}");
    let no_tool = tool_outcome(&mut client, "nope", json!({})).await;
    assert!(no_tool.is_err(), "{no_tool:?}");

    assert_eq!(observe(&mut client, &guard).await, before);
    // And the session still takes the next call.
    call(&mut client, rename, json!({ "node": guard, "name": "Desk Guard" }))
        .await
        .unwrap();
    let node = call(
        &mut client,
        api::EDITOR_SESSION_WORLD_NODES_GET_NODE,
        json!({ "node": guard }),
    )
    .await
    .unwrap();
    assert_eq!(node["name"], "Desk Guard");
    client.shutdown().await;
}

#[tokio::test]
async fn an_agent_does_not_reach_a_route_the_command_line_does() {
    let project = project_fixture();
    let (_session, mut client) = open(project.path()).await;
    let unmarked = api::EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE;

    let listed = tool_outcome(&mut client, "list", json!({ "operation": unmarked })).await;
    assert!(listed.is_err(), "{listed:?}");
    let refused = tool_outcome(
        &mut client,
        "run",
        json!({ "operation": unmarked, "args": { "label": "Scope" } }),
    )
    .await
    .unwrap_err();
    assert!(refused.contains("not_for_agents"), "{refused}");

    let marked = tool_outcome(
        &mut client,
        "list",
        json!({ "operation": api::EDITOR_SESSION_SNAPSHOT }),
    )
    .await;
    assert_eq!(marked.unwrap()["tools"][0]["name"], api::EDITOR_SESSION_SNAPSHOT);

    let cli = success(project.path(), &["editor", "headless", "list", unmarked, "--schema"]);
    assert_eq!(cli["tools"][0]["name"], unmarked);
    client.shutdown().await;
}

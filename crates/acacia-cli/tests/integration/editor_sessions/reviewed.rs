use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};
use wait_timeout::ChildExt;

use super::super::support::{copy_dir_recursive, fixture_root};
use super::{Session, prepare_pinned_dotnet_sdk, run, success};

const PROJECT_NAME: &str = "editor-authoring";
const WORLD_ID: &str = "81000000-0000-4000-8000-000000000001";
const WORLD_NAME: &str = "main";
const WORLD_PATH: &str = "assets/worlds/main.acacia";
const WORLD_ROOT_ID: &str = "81000000-0000-4000-8000-000000000010";
const CAMERA_ID: &str = "81000000-0000-4000-8000-000000000011";
const DISABLED_ROOT_ID: &str = "81000000-0000-4000-8000-000000000012";

const SNAPSHOT_API: &str = "Acacia.Editor.Headless.Snapshot";
const CREATE_API: &str = "Acacia.Editor.World.WorldNodes.CreateNode";
const SELECTION_SET_API: &str = "Acacia.Editor.World.Selection.Set";
const SELECTION_NODES_API: &str = "Acacia.Editor.World.Selection.Nodes";
const RENAME_API: &str = "Acacia.Editor.World.WorldNodes.Rename";
const SET_ENABLED_API: &str = "Acacia.Editor.World.WorldNodes.SetEnabled";
const GET_TRANSFORM_3D_API: &str = "Acacia.Editor.World.WorldNodes.GetTransform3D";
const DOCUMENT_CURRENT_API: &str = "Acacia.Editor.World.WorldDocument.Current";
const DOCUMENT_ROOTS_API: &str = "Acacia.Editor.World.WorldDocument.Roots";
const DOCUMENT_SAVE_API: &str = "Acacia.Editor.World.WorldDocument.Save";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProtocolProjection {
    project_name: String,
    nodes: Vec<ProtocolNodeProjection>,
    selected_node_id: String,
    selected_node_name: String,
    is_world_dirty: bool,
    is_asset_registry_dirty: bool,
    is_project_settings_dirty: bool,
    are_scripts_dirty: bool,
    is_project_dirty: bool,
    can_save_world: bool,
    can_undo: bool,
    can_redo: bool,
    undo_label: String,
    redo_label: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProtocolNodeProjection {
    node: String,
    name: String,
    parent: Option<String>,
    sibling_index: i64,
    is_active: bool,
}

fn copy_authoring_project() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    copy_dir_recursive(&fixture_root("editor_authoring"), temp.path());
    temp
}

fn start_session(project: &Path) -> Session<'_> {
    let started = success(project, &["editor", "headless", "run", "session.start"]);
    assert_eq!(started["mode"], "headless");
    Session {
        project,
        id: started["session"].as_str().unwrap().into(),
        socket: started["socket"].as_str().unwrap().into(),
    }
}

fn headless_run(session: &Session<'_>, operation: &str, args: Option<Value>) -> Value {
    let mut command = vec![
        "editor".to_owned(),
        "headless".to_owned(),
        "--session".to_owned(),
        session.id.clone(),
        "run".to_owned(),
        operation.to_owned(),
    ];
    if let Some(args) = args {
        command.push("--args".to_owned());
        command.push(args.to_string());
    }
    let refs: Vec<&str> = command.iter().map(String::as_str).collect();
    let response = success(session.project, &refs);
    assert_eq!(response["status"], "succeeded", "{response}");
    response["result"]["value"].clone()
}

fn headless_snapshot(session: &Session<'_>) -> Value {
    headless_run(session, SNAPSHOT_API, None)
}

fn assert_node_fields(node: &Value, id: &str, name: &str, parent: Option<&str>, order: i64, active: bool) {
    assert_eq!(node["node"], json!(id), "{node}");
    assert_eq!(node["name"], json!(name), "{node}");
    assert_eq!(
        node["parent"],
        parent.map_or(Value::Null, |value| json!(value)),
        "{node}"
    );
    assert_eq!(node["siblingIndex"], json!(order), "{node}");
    assert_eq!(node["isActive"], json!(active), "{node}");
}

fn assert_empty_selection(snapshot: &Value) {
    assert_eq!(snapshot["selectedNodeId"], "");
    assert_eq!(snapshot["selectedNodeName"], "");
    assert_eq!(snapshot["selectedAssetId"], "");
    assert_eq!(snapshot["inspectorTargetId"], "");
    assert_eq!(snapshot["inspectorTargetType"], "none");
    assert_eq!(snapshot["inspectorSelectionCount"], 0);
}

fn assert_node_selection(snapshot: &Value, id: &str, name: &str) {
    assert_eq!(snapshot["selectedNodeId"], id);
    assert_eq!(snapshot["selectedNodeName"], name);
    assert_eq!(snapshot["selectedAssetId"], "");
    assert_eq!(snapshot["inspectorTargetId"], id);
    assert_eq!(snapshot["inspectorTargetType"], "node");
    assert_eq!(snapshot["inspectorSelectionCount"], 1);
}

fn assert_dirty(snapshot: &Value, world_and_project: bool) {
    assert_eq!(snapshot["isWorldDirty"], world_and_project);
    assert_eq!(snapshot["isAssetRegistryDirty"], false);
    assert_eq!(snapshot["isProjectSettingsDirty"], false);
    assert_eq!(snapshot["areScriptsDirty"], false);
    assert_eq!(snapshot["isProjectDirty"], world_and_project);
    assert_eq!(snapshot["canSaveWorld"], true);
}

fn assert_history(snapshot: &Value, can_undo: bool, undo_label: &str) {
    assert_eq!(snapshot["canUndo"], can_undo);
    assert_eq!(snapshot["canRedo"], false);
    assert_eq!(snapshot["undoLabel"], undo_label);
    assert_eq!(snapshot["redoLabel"], "");
}

fn assert_initial_state(session: &Session<'_>, project: &Path) {
    let snapshot = headless_snapshot(session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let expected_root = fs::canonicalize(project).unwrap().display().to_string();
    assert_eq!(snapshot["projectPath"], expected_root);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true);
    assert_empty_selection(&snapshot);
    assert_dirty(&snapshot, false);
    assert_history(&snapshot, false, "");

    assert_eq!(headless_run(session, SELECTION_NODES_API, None), json!([]));
    assert_eq!(
        headless_run(session, DOCUMENT_CURRENT_API, None),
        json!({ "id": WORLD_PATH, "path": WORLD_PATH, "name": WORLD_NAME })
    );
    assert_eq!(
        headless_run(session, DOCUMENT_ROOTS_API, Some(json!({ "id": WORLD_PATH }))),
        json!([WORLD_ROOT_ID, DISABLED_ROOT_ID])
    );

    let world_xform = headless_run(session, GET_TRANSFORM_3D_API, Some(json!({ "node": WORLD_ROOT_ID })));
    assert_transform_3d(&world_xform, [0.0, 0.0, 0.0]);
    let camera_xform = headless_run(session, GET_TRANSFORM_3D_API, Some(json!({ "node": CAMERA_ID })));
    assert_transform_3d(&camera_xform, [0.0, 2.0, -6.0]);

    let disabled_xform_args = json!({ "node": DISABLED_ROOT_ID }).to_string();
    let disabled_xform = run(
        session.project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "run",
            GET_TRANSFORM_3D_API,
            "--args",
            &disabled_xform_args,
        ],
    );
    assert!(!disabled_xform.status.success());
}

fn assert_transform_3d(transform: &Value, expected_pos: [f64; 3]) {
    let pos = transform["position"].as_array().unwrap();
    let rot = transform["rotation"].as_array().unwrap();
    let scale = transform["scale"].as_array().unwrap();
    let expected_rot = [0.0_f64, 0.0, 0.0, 1.0];
    let expected_scale = [1.0_f64, 1.0, 1.0];
    for (idx, exp) in expected_pos.iter().enumerate() {
        assert_eq!(pos[idx].as_f64().unwrap() as f32, *exp as f32);
    }
    for (idx, exp) in expected_rot.iter().enumerate() {
        assert_eq!(rot[idx].as_f64().unwrap() as f32, *exp as f32);
    }
    for (idx, exp) in expected_scale.iter().enumerate() {
        assert_eq!(scale[idx].as_f64().unwrap() as f32, *exp as f32);
    }
}

fn is_canonical_distinct_uuid_v4(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].into_iter().all(|index| bytes.get(index) == Some(&b'-'))
        && bytes.get(14) == Some(&b'4')
        && bytes
            .get(19)
            .is_some_and(|value| matches!(value, b'8' | b'9' | b'a' | b'b'))
        && bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 8 | 13 | 18 | 23) || byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
        })
        && ![WORLD_ROOT_ID, CAMERA_ID, DISABLED_ROOT_ID].contains(&id)
}

fn expected_saved_world() -> String {
    format!(
        r#"[node_file]
id = "{WORLD_ID}"
name = "{WORLD_NAME}"
format_version = {node_format}

[node_file.settings]

[[node]]
id = "{WORLD_ROOT_ID}"
name = "World"
order = 0
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    0.0,
    0.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]

[[node]]
id = "{DISABLED_ROOT_ID}"
name = "Disabled Root"
order = 1
dimension = "general"

[node.components."acacia.core.Disabled"]

[[node]]
id = "{CAMERA_ID}"
name = "Main Camera"
order = 0
parent = "{WORLD_ROOT_ID}"
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    2.0,
    -6.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

#[test]
fn each_editor_authoring_action_creates_top_level_node() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let session = start_session(project);
    assert_initial_state(&session, project);

    let created = headless_run(
        &session,
        CREATE_API,
        Some(json!({ "options": { "name": "Gameplay Root", "dimension": "3d" } })),
    );
    let created_id = created.as_str().expect("created node uuid").to_owned();
    assert!(
        is_canonical_distinct_uuid_v4(&created_id),
        "unexpected node id: {created_id}"
    );

    assert_eq!(
        headless_run(&session, DOCUMENT_ROOTS_API, Some(json!({ "id": WORLD_PATH }))),
        json!([WORLD_ROOT_ID, DISABLED_ROOT_ID, created_id])
    );
    let snapshot = headless_snapshot(&session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 4, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true);
    assert_node_fields(&nodes[3], &created_id, "Gameplay Root", None, 2, true);
    let created_xform = headless_run(&session, GET_TRANSFORM_3D_API, Some(json!({ "node": created_id })));
    assert_transform_3d(&created_xform, [0.0, 0.0, 0.0]);
    assert_node_selection(&snapshot, &created_id, "Gameplay Root");
    assert_eq!(headless_run(&session, SELECTION_NODES_API, None), json!([created_id]));
    assert_dirty(&snapshot, true);
    assert_history(&snapshot, true, "Create node Gameplay Root");
}

#[test]
fn each_editor_authoring_action_selects_camera() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let session = start_session(project);
    assert_initial_state(&session, project);

    headless_run(&session, SELECTION_SET_API, Some(json!({ "node": CAMERA_ID })));
    let snapshot = headless_snapshot(&session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true);
    assert_node_selection(&snapshot, CAMERA_ID, "Camera");
    assert_eq!(headless_run(&session, SELECTION_NODES_API, None), json!([CAMERA_ID]));
    assert_dirty(&snapshot, false);
    assert_history(&snapshot, true, "Select node Camera");
}

#[test]
fn each_editor_authoring_action_renames_camera() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let session = start_session(project);
    assert_initial_state(&session, project);

    headless_run(
        &session,
        RENAME_API,
        Some(json!({ "node": CAMERA_ID, "name": "Gameplay Camera" })),
    );
    let snapshot = headless_snapshot(&session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Gameplay Camera", Some(WORLD_ROOT_ID), 0, true);
    let camera_xform = headless_run(&session, GET_TRANSFORM_3D_API, Some(json!({ "node": CAMERA_ID })));
    assert_transform_3d(&camera_xform, [0.0, 2.0, -6.0]);
    // Public WorldNodes.Rename selects the target node before renaming.
    assert_node_selection(&snapshot, CAMERA_ID, "Gameplay Camera");
    assert_eq!(headless_run(&session, SELECTION_NODES_API, None), json!([CAMERA_ID]));
    assert_dirty(&snapshot, true);
    assert_history(&snapshot, true, "Rename node Camera");
}

#[test]
fn each_editor_authoring_action_disables_camera() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let session = start_session(project);
    assert_initial_state(&session, project);

    headless_run(
        &session,
        SET_ENABLED_API,
        Some(json!({ "node": CAMERA_ID, "enabled": false })),
    );
    let snapshot = headless_snapshot(&session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, false);
    assert_empty_selection(&snapshot);
    assert_eq!(headless_run(&session, SELECTION_NODES_API, None), json!([]));
    assert_dirty(&snapshot, true);
    assert_history(&snapshot, true, "Set Camera active state");
}

#[test]
fn each_editor_authoring_action_enables_disabled_root() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let session = start_session(project);
    assert_initial_state(&session, project);

    headless_run(
        &session,
        SET_ENABLED_API,
        Some(json!({ "node": DISABLED_ROOT_ID, "enabled": true })),
    );
    let snapshot = headless_snapshot(&session);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, true);
    assert_node_fields(&nodes[2], CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true);
    assert_empty_selection(&snapshot);
    assert_eq!(headless_run(&session, SELECTION_NODES_API, None), json!([]));
    assert_dirty(&snapshot, true);
    assert_history(&snapshot, true, "Set Disabled Root active state");
}

#[test]
fn saving_and_reopening_preserves_reviewed_disk_bytes_and_semantics() {
    let temp = copy_authoring_project();
    let project = temp.path();
    let world_file = project.join(WORLD_PATH);
    let initial_bytes = fs::read(&world_file).unwrap();
    let canonical = expected_saved_world();
    assert_ne!(initial_bytes, canonical.as_bytes());

    let session = start_session(project);
    assert_initial_state(&session, project);

    headless_run(
        &session,
        RENAME_API,
        Some(json!({ "node": CAMERA_ID, "name": "Main Camera" })),
    );
    let renamed = headless_snapshot(&session);
    assert_node_fields(
        &renamed["nodes"][2],
        CAMERA_ID,
        "Main Camera",
        Some(WORLD_ROOT_ID),
        0,
        true,
    );
    assert_node_selection(&renamed, CAMERA_ID, "Main Camera");
    assert_dirty(&renamed, true);
    assert_history(&renamed, true, "Rename node Camera");

    headless_run(&session, DOCUMENT_SAVE_API, Some(json!({ "id": WORLD_PATH })));
    let saved_snapshot = headless_snapshot(&session);
    assert_node_fields(
        &saved_snapshot["nodes"][2],
        CAMERA_ID,
        "Main Camera",
        Some(WORLD_ROOT_ID),
        0,
        true,
    );
    assert_dirty(&saved_snapshot, false);
    assert_history(&saved_snapshot, true, "Rename node Camera");

    let saved_bytes = fs::read(&world_file).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&saved_bytes),
        canonical,
        "saved world bytes differ from reviewed canonical world"
    );

    drop(session);

    let reopened = start_session(project);
    let reopened_bytes = fs::read(&world_file).unwrap();
    assert_eq!(reopened_bytes, saved_bytes);

    let snapshot = headless_snapshot(&reopened);
    assert_eq!(snapshot["projectName"], PROJECT_NAME);
    let expected_root = fs::canonicalize(project).unwrap().display().to_string();
    assert_eq!(snapshot["projectPath"], expected_root);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{snapshot}");
    assert_node_fields(&nodes[0], WORLD_ROOT_ID, "World", None, 0, true);
    assert_node_fields(&nodes[1], DISABLED_ROOT_ID, "Disabled Root", None, 1, false);
    assert_node_fields(&nodes[2], CAMERA_ID, "Main Camera", Some(WORLD_ROOT_ID), 0, true);
    assert_empty_selection(&snapshot);
    assert_eq!(headless_run(&reopened, SELECTION_NODES_API, None), json!([]));
    assert_dirty(&snapshot, false);
    assert_history(&snapshot, false, "");
    let camera_xform = headless_run(&reopened, GET_TRANSFORM_3D_API, Some(json!({ "node": CAMERA_ID })));
    assert_transform_3d(&camera_xform, [0.0, 2.0, -6.0]);
}

struct NdjsonChild {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl NdjsonChild {
    fn spawn(project: &Path) -> Self {
        prepare_pinned_dotnet_sdk();
        let mut child = Command::new(env!("CARGO_BIN_EXE_acacia"))
            .current_dir(project)
            .args([
                "internal",
                "editor",
                "--project",
                &project.display().to_string(),
                "session",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn internal editor NDJSON session");
        let stdin = child.stdin.take().expect("NDJSON stdin");
        let stdout = BufReader::new(child.stdout.take().expect("NDJSON stdout"));
        Self {
            child,
            stdin: Some(stdin),
            stdout,
        }
    }

    fn request(&mut self, request: &Value) -> Value {
        let stdin = self.stdin.as_mut().expect("NDJSON stdin active");
        writeln!(stdin, "{request}").expect("write NDJSON request");
        stdin.flush().expect("flush NDJSON request");
        let mut line = String::new();
        let bytes = self.stdout.read_line(&mut line).expect("read NDJSON response");
        assert!(bytes > 0, "NDJSON session closed stdout unexpectedly");
        serde_json::from_str(&line).expect("parse NDJSON response")
    }

    fn finish(mut self) {
        drop(self.stdin.take());
        let status = self
            .child
            .wait_timeout(Duration::from_secs(30))
            .expect("wait on NDJSON child")
            .unwrap_or_else(|| {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!("NDJSON session did not exit cleanly");
            });
        assert!(status.success(), "NDJSON session failed: {status}");
    }
}

impl Drop for NdjsonChild {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn socket_request(stream: &mut UnixStream, reader: &mut BufReader<UnixStream>, request: &Value) -> Value {
    writeln!(stream, "{request}").expect("write socket control request");
    stream.flush().expect("flush socket control request");
    let mut line = String::new();
    let bytes = reader.read_line(&mut line).expect("read socket control response");
    assert!(bytes > 0, "socket control closed unexpectedly");
    serde_json::from_str(&line).expect("parse socket control response")
}

fn socket_run(stream: &mut UnixStream, reader: &mut BufReader<UnixStream>, request: &Value) -> Value {
    let submitted = socket_request(
        stream,
        reader,
        &json!({
            "api": "agentic.run",
            "arguments": { "operation": request["api"], "args": request["arguments"] },
        }),
    );
    assert!(submitted["error"].is_null(), "socket run error: {submitted}");
    let mut job = submitted["value"].clone();
    let job_id = job["jobId"].clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while matches!(job["status"].as_str(), Some("queued" | "running")) {
        assert!(std::time::Instant::now() < deadline, "socket run timed out: {job}");
        std::thread::sleep(Duration::from_millis(5));
        let observed = socket_request(
            stream,
            reader,
            &json!({ "api": "agentic.observe", "arguments": { "jobId": job_id } }),
        );
        assert!(observed["error"].is_null(), "socket observe error: {observed}");
        job = observed["value"]["job"].clone();
    }
    assert_eq!(job["status"], "succeeded", "socket run failed: {job}");
    job["result"]["value"].clone()
}

fn project_protocol(response: &Value) -> ProtocolProjection {
    assert!(response["error"].is_null(), "snapshot error: {response}");
    assert_eq!(response["message"], "", "{response}");
    assert_eq!(response["refreshHints"], json!([]), "{response}");
    serde_json::from_value(response["value"].clone()).expect("decode protocol projection")
}

fn reviewed_sequence() -> Vec<Value> {
    vec![
        json!({ "api": SELECTION_SET_API, "arguments": { "node": CAMERA_ID } }),
        json!({ "api": RENAME_API, "arguments": { "node": CAMERA_ID, "name": "Main Camera" } }),
        json!({ "api": SET_ENABLED_API, "arguments": { "node": DISABLED_ROOT_ID, "enabled": true } }),
    ]
}

fn expected_sequence_responses() -> Vec<Value> {
    vec![
        json!({
            "value": null,
            "error": null,
            "message": "Node selection updated.",
            "refreshHints": ["Inspector", "Console", "History"],
        }),
        json!({
            "value": null,
            "error": null,
            "message": format!("Renamed node {CAMERA_ID} to Main Camera."),
            "refreshHints": ["World", "Inspector", "Console", "History"],
        }),
        json!({
            "value": null,
            "error": null,
            "message": format!("Updated node {DISABLED_ROOT_ID} active state."),
            "refreshHints": ["World", "Inspector", "Console", "History"],
        }),
    ]
}

fn expected_protocol_initial() -> ProtocolProjection {
    ProtocolProjection {
        project_name: PROJECT_NAME.to_owned(),
        nodes: vec![
            ProtocolNodeProjection {
                node: WORLD_ROOT_ID.to_owned(),
                name: "World".to_owned(),
                parent: None,
                sibling_index: 0,
                is_active: true,
            },
            ProtocolNodeProjection {
                node: DISABLED_ROOT_ID.to_owned(),
                name: "Disabled Root".to_owned(),
                parent: None,
                sibling_index: 1,
                is_active: false,
            },
            ProtocolNodeProjection {
                node: CAMERA_ID.to_owned(),
                name: "Camera".to_owned(),
                parent: Some(WORLD_ROOT_ID.to_owned()),
                sibling_index: 0,
                is_active: true,
            },
        ],
        selected_node_id: String::new(),
        selected_node_name: String::new(),
        is_world_dirty: false,
        is_asset_registry_dirty: false,
        is_project_settings_dirty: false,
        are_scripts_dirty: false,
        is_project_dirty: false,
        can_save_world: true,
        can_undo: false,
        can_redo: false,
        undo_label: String::new(),
        redo_label: String::new(),
    }
}

fn expected_protocol_edited() -> ProtocolProjection {
    ProtocolProjection {
        project_name: PROJECT_NAME.to_owned(),
        nodes: vec![
            ProtocolNodeProjection {
                node: WORLD_ROOT_ID.to_owned(),
                name: "World".to_owned(),
                parent: None,
                sibling_index: 0,
                is_active: true,
            },
            ProtocolNodeProjection {
                node: DISABLED_ROOT_ID.to_owned(),
                name: "Disabled Root".to_owned(),
                parent: None,
                sibling_index: 1,
                is_active: true,
            },
            ProtocolNodeProjection {
                node: CAMERA_ID.to_owned(),
                name: "Main Camera".to_owned(),
                parent: Some(WORLD_ROOT_ID.to_owned()),
                sibling_index: 0,
                is_active: true,
            },
        ],
        selected_node_id: CAMERA_ID.to_owned(),
        selected_node_name: "Main Camera".to_owned(),
        is_world_dirty: true,
        is_asset_registry_dirty: false,
        is_project_settings_dirty: false,
        are_scripts_dirty: false,
        is_project_dirty: true,
        can_save_world: true,
        can_undo: true,
        can_redo: false,
        undo_label: "Set Disabled Root active state".to_owned(),
        redo_label: String::new(),
    }
}

#[test]
fn direct_control_and_ndjson_process_match_reviewed_sequence() {
    let direct_temp = copy_authoring_project();
    let ndjson_temp = copy_authoring_project();
    assert_eq!(
        fs::read(direct_temp.path().join(WORLD_PATH)).unwrap(),
        fs::read(ndjson_temp.path().join(WORLD_PATH)).unwrap()
    );

    let direct_session = start_session(direct_temp.path());
    let mut direct_stream = UnixStream::connect(&direct_session.socket).expect("connect control socket");
    direct_stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("set socket timeout");
    let mut direct_reader = BufReader::new(direct_stream.try_clone().expect("clone stream"));

    let mut ndjson = NdjsonChild::spawn(ndjson_temp.path());

    let snapshot_req = json!({ "api": SNAPSHOT_API, "arguments": {} });
    let direct_initial: ProtocolProjection =
        serde_json::from_value(socket_run(&mut direct_stream, &mut direct_reader, &snapshot_req))
            .expect("decode direct protocol projection");
    let ndjson_initial = project_protocol(&ndjson.request(&snapshot_req));
    let expected_initial = expected_protocol_initial();
    assert_eq!(direct_initial, expected_initial);
    assert_eq!(ndjson_initial, expected_initial);

    let requests = reviewed_sequence();
    let direct_values: Vec<Value> = requests
        .iter()
        .map(|req| socket_run(&mut direct_stream, &mut direct_reader, req))
        .collect();
    let ndjson_responses: Vec<Value> = requests.iter().map(|req| ndjson.request(req)).collect();

    let expected_responses = expected_sequence_responses();
    let expected_values: Vec<Value> = expected_responses.iter().map(|resp| resp["value"].clone()).collect();
    assert_eq!(direct_values, expected_values);
    assert_eq!(ndjson_responses, expected_responses);

    let direct_final: ProtocolProjection =
        serde_json::from_value(socket_run(&mut direct_stream, &mut direct_reader, &snapshot_req))
            .expect("decode direct protocol projection");
    let ndjson_final = project_protocol(&ndjson.request(&snapshot_req));
    let expected_edited = expected_protocol_edited();
    assert_eq!(direct_final, expected_edited);
    assert_eq!(ndjson_final, expected_edited);
    assert_eq!(direct_final, ndjson_final);

    drop(direct_reader);
    drop(direct_stream);
    drop(direct_session);
    ndjson.finish();
}

#[test]
fn malformed_ndjson_rename_leaves_every_editor_projection_unchanged() {
    let temp = copy_authoring_project();
    let world_file = temp.path().join(WORLD_PATH);
    let disk_before = fs::read(&world_file).unwrap();

    let mut ndjson = NdjsonChild::spawn(temp.path());
    let snapshot_req = json!({ "api": SNAPSHOT_API, "arguments": {} });
    let before = project_protocol(&ndjson.request(&snapshot_req));
    assert_eq!(before, expected_protocol_initial());

    let malformed_req = json!({
        "api": RENAME_API,
        "arguments": { "node": CAMERA_ID },
    });
    let response = ndjson.request(&malformed_req);
    assert_eq!(
        response,
        json!({
            "value": null,
            "error": {
                "kind": "InvalidArguments",
                "message": format!("Route '{RENAME_API}' requires argument 'name'."),
            },
            "message": "",
            "refreshHints": [],
        })
    );

    let after = project_protocol(&ndjson.request(&snapshot_req));
    assert_eq!(after, before);

    ndjson.finish();
    let disk_after = fs::read(&world_file).unwrap();
    assert_eq!(disk_after, disk_before);
}

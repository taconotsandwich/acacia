use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread::{self, JoinHandle},
    time::Duration,
};

use acacia_editor::host::EditorHost;
use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use serde::Deserialize;

use crate::{
    identify_fixture_source, FixtureIdentity, FixtureSourceKind, FixtureWorkspace,
    ScenarioProcessId, ScenarioProcessRegistry,
};

use super::super::super::executable_artifacts::{ExecutableRole, RequiredExecutableArtifact};
use super::support::{
    DirectEditorFixture, CAMERA_ID, DISABLED_ROOT_ID, FIXTURE_NAME, WORLD_ROOT_ID,
};

const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(60);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const SNAPSHOT_API: &str = "Acacia.Editor.Headless.Snapshot";
const SELECTION_API: &str = "Acacia.Editor.World.Selection.Set";
const RENAME_API: &str = "Acacia.Editor.World.WorldNodes.Rename";
const SET_ENABLED_API: &str = "Acacia.Editor.World.WorldNodes.SetEnabled";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ReviewedEditorProjection {
    project_name: String,
    nodes: Vec<ReviewedNodeProjection>,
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
struct ReviewedNodeProjection {
    node: String,
    name: String,
    parent: Option<String>,
    sibling_index: i64,
    is_active: bool,
}

struct NdjsonEditorFixture {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    acacia_cli: RequiredExecutableArtifact,
    import_worker: RequiredExecutableArtifact,
    processes: ScenarioProcessRegistry,
    process: ScenarioProcessId,
    stdin: Option<ChildStdin>,
    replies: Receiver<Result<String, String>>,
    reader: Option<JoinHandle<()>>,
    stderr_path: PathBuf,
    finished: bool,
}

impl NdjsonEditorFixture {
    fn open() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture immutable editor-authoring fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy editor fixture");
        let acacia_cli = RequiredExecutableArtifact::from_environment(ExecutableRole::AcaciaCli)
            .expect("bind the exact acacia CLI before starting the NDJSON process");
        let import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .expect("bind the exact import worker before starting the NDJSON process");
        let stderr_path = workspace.scenario_root().join("editor-ndjson.stderr");
        let stderr = File::create(&stderr_path).expect("create editor NDJSON stderr capture");

        let mut command = Command::new(acacia_cli.canonical_path());
        command
            .arg("editor")
            .arg("--project")
            .arg(workspace.working_root())
            .arg("session")
            .env(
                ExecutableRole::ImportWorker.environment_variable(),
                import_worker.canonical_path(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr));

        let mut processes = ScenarioProcessRegistry::default();
        let process = processes
            .spawn("editor-ndjson-process", &mut command)
            .expect("spawn real editor NDJSON process in scenario containment");
        let stdin = processes
            .take_stdin(process)
            .expect("take editor NDJSON stdin")
            .expect("editor NDJSON stdin must be piped");
        let stdout = processes
            .take_stdout(process)
            .expect("take editor NDJSON stdout")
            .expect("editor NDJSON stdout must be piped");
        let (sender, replies) = mpsc::sync_channel(1);
        let reader = thread::Builder::new()
            .name("acacia-acceptance-editor-ndjson-reader".to_owned())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) => {
                            let _ = sender.send(Err(
                                "editor NDJSON process closed stdout before another response"
                                    .to_owned(),
                            ));
                            break;
                        }
                        Ok(_) if line.trim().is_empty() => {}
                        Ok(_) => {
                            if sender.send(Ok(line.trim_end().to_owned())).is_err() {
                                break;
                            }
                        }
                        Err(error) => {
                            let _ =
                                sender.send(Err(format!("read editor NDJSON response: {error}")));
                            break;
                        }
                    }
                }
            })
            .expect("start editor NDJSON response reader");

        Self {
            identity,
            workspace: Some(workspace),
            acacia_cli,
            import_worker,
            processes,
            process,
            stdin: Some(stdin),
            replies,
            reader: Some(reader),
            stderr_path,
            finished: false,
        }
    }

    fn request(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        assert!(
            !self
                .processes
                .root_has_exited(self.process)
                .expect("inspect editor NDJSON child"),
            "the long-lived editor NDJSON process exited before its next request"
        );
        let encoded = acacia_editor_protocol::encode_request(request)
            .expect("encode reviewed editor NDJSON request");
        let stdin = self
            .stdin
            .as_mut()
            .expect("editor NDJSON stdin must remain open while requests run");
        stdin
            .write_all(encoded.as_bytes())
            .expect("write editor NDJSON request");
        stdin
            .write_all(b"\n")
            .expect("terminate editor NDJSON request");
        stdin.flush().expect("flush editor NDJSON request");

        let reply = match self.replies.recv_timeout(RESPONSE_TIMEOUT) {
            Ok(Ok(reply)) => reply,
            Ok(Err(error)) => panic!("{error}\n{}", self.stderr()),
            Err(RecvTimeoutError::Timeout) => {
                panic!("editor NDJSON response timed out\n{}", self.stderr())
            }
            Err(RecvTimeoutError::Disconnected) => {
                panic!(
                    "editor NDJSON response reader disconnected\n{}",
                    self.stderr()
                )
            }
        };
        acacia_editor_protocol::decode_response(&reply)
            .unwrap_or_else(|error| panic!("decode editor response `{reply}`: {error}"))
    }

    fn working_root(&self) -> &Path {
        self.workspace
            .as_ref()
            .expect("editor NDJSON workspace must remain installed")
            .working_root()
    }

    fn world_bytes(&self) -> Vec<u8> {
        fs::read(self.working_root().join("assets/worlds/main.acacia"))
            .expect("read isolated editor world bytes")
    }

    fn finish(mut self) {
        self.stdin.take();
        let status = self
            .processes
            .wait_for_exit(self.process, CHILD_EXIT_TIMEOUT)
            .unwrap_or_else(|error| panic!("{error}\n{}", self.stderr()));
        assert!(
            status.success(),
            "editor NDJSON child failed with {status}\n{}",
            self.stderr()
        );
        let terminate = self.processes.terminate_all();
        assert!(
            terminate.failures.is_empty(),
            "terminate editor NDJSON containment failed: {:?}",
            terminate.failures
        );
        let reap = self.processes.reap_all();
        assert!(
            reap.failures.is_empty(),
            "reap editor NDJSON containment failed: {:?}",
            reap.failures
        );
        assert!(
            self.processes.all_reaped(),
            "editor NDJSON child tree must be reaped before workspace removal"
        );
        if let Some(reader) = self.reader.take() {
            reader.join().expect("join editor NDJSON response reader");
        }
        assert!(
            self.stderr().is_empty(),
            "editor NDJSON child emitted unexpected stderr:\n{}",
            self.stderr()
        );
        self.acacia_cli
            .validate_unchanged()
            .expect("acacia CLI executable must remain byte-for-byte unchanged");
        self.import_worker
            .validate_unchanged()
            .expect("import worker executable must remain byte-for-byte unchanged");
        let workspace = self
            .workspace
            .take()
            .expect("editor NDJSON workspace must be removed exactly once");
        let scenario_root = workspace.scenario_root().to_owned();
        workspace
            .remove()
            .expect("remove editor NDJSON workspace after child reaping");
        assert!(!scenario_root.exists());
        self.identity
            .validate_current_source()
            .expect("editor fixture source must remain byte-for-byte immutable");
        self.finished = true;
    }

    fn stderr(&self) -> String {
        fs::read_to_string(&self.stderr_path).unwrap_or_default()
    }
}

impl Drop for NdjsonEditorFixture {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.stdin.take();
        let _ = self.processes.emergency_cleanup();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if self.processes.all_reaped() {
            if let Some(workspace) = self.workspace.take() {
                let _ = workspace.remove();
            }
        }
    }
}

#[test]
fn direct_and_real_long_lived_ndjson_process_match_the_reviewed_sequence() {
    let requests = reviewed_sequence();
    let (direct_responses, direct_projection) = run_direct(&requests);
    assert_eq!(direct_responses, expected_sequence_responses());
    assert_eq!(direct_projection, expected_edited_projection());

    let mut ndjson = NdjsonEditorFixture::open();
    let ndjson_responses = requests
        .iter()
        .map(|request| ndjson.request(request))
        .collect::<Vec<_>>();
    let ndjson_projection = snapshot_projection(&ndjson.request(&snapshot_request()));

    assert_eq!(ndjson_responses, expected_sequence_responses());
    assert_eq!(ndjson_responses, direct_responses);
    assert_eq!(ndjson_projection, expected_edited_projection());
    assert_eq!(ndjson_projection, direct_projection);
    ndjson.finish();
}

#[test]
fn malformed_ndjson_rename_returns_invalid_arguments_without_mutation() {
    let mut fixture = NdjsonEditorFixture::open();
    let disk_before = fixture.world_bytes();
    let snapshot_before = fixture.request(&snapshot_request());
    assert_eq!(
        snapshot_projection(&snapshot_before),
        expected_initial_projection()
    );

    let malformed = EditorHostRequest::new(RENAME_API)
        .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned()));
    let response = fixture.request(&malformed);
    assert_eq!(
        response,
        EditorHostResponse {
            value: None,
            error: Some(EditorHostError {
                kind: EditorHostErrorKind::InvalidArguments,
                message: format!("Route '{RENAME_API}' requires argument 'name'."),
            }),
            message: String::new(),
            refresh_hints: Vec::new(),
        }
    );

    let snapshot_after = fixture.request(&snapshot_request());
    assert_eq!(snapshot_after, snapshot_before);
    assert_eq!(
        snapshot_projection(&snapshot_after),
        expected_initial_projection()
    );
    assert_eq!(fixture.world_bytes(), disk_before);
    fixture.finish();
}

fn run_direct(
    requests: &[EditorHostRequest],
) -> (Vec<EditorHostResponse>, ReviewedEditorProjection) {
    let mut fixture = DirectEditorFixture::open();
    let host = EditorHost::new();
    let responses = requests
        .iter()
        .cloned()
        .map(|request| host.dispatch(&mut fixture.session, request))
        .collect::<Vec<_>>();
    let projection = snapshot_projection(&host.dispatch(&mut fixture.session, snapshot_request()));
    fixture.finish();
    (responses, projection)
}

fn reviewed_sequence() -> Vec<EditorHostRequest> {
    vec![
        EditorHostRequest::new(SELECTION_API)
            .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned())),
        EditorHostRequest::new(RENAME_API)
            .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned()))
            .with_argument("name", EditorHostValue::String("Main Camera".to_owned())),
        EditorHostRequest::new(SET_ENABLED_API)
            .with_argument("node", EditorHostValue::String(DISABLED_ROOT_ID.to_owned()))
            .with_argument("enabled", EditorHostValue::Bool(true)),
    ]
}

fn expected_sequence_responses() -> Vec<EditorHostResponse> {
    vec![
        successful_command(
            "Node selection updated.",
            &["Inspector", "Console", "History"],
        ),
        successful_command(
            "Renamed selected node to Main Camera.",
            &["World", "Inspector", "Console", "History"],
        ),
        successful_command(
            &format!("Updated node {DISABLED_ROOT_ID} active state."),
            &["World", "Inspector", "Console", "History"],
        ),
    ]
}

fn successful_command(message: &str, hints: &[&str]) -> EditorHostResponse {
    EditorHostResponse {
        value: None,
        error: None,
        message: message.to_owned(),
        refresh_hints: hints.iter().map(|hint| (*hint).to_owned()).collect(),
    }
}

fn snapshot_request() -> EditorHostRequest {
    EditorHostRequest::new(SNAPSHOT_API)
}

fn snapshot_projection(response: &EditorHostResponse) -> ReviewedEditorProjection {
    assert_eq!(response.error, None);
    assert_eq!(response.message, "");
    assert!(response.refresh_hints.is_empty());
    let value = response
        .value
        .as_ref()
        .expect("Headless.Snapshot must return a value");
    serde_json::from_value(
        serde_json::to_value(value).expect("encode public editor snapshot value"),
    )
    .expect("project reviewed fields from public editor snapshot")
}

fn expected_initial_projection() -> ReviewedEditorProjection {
    expected_projection(
        vec![
            reviewed_node(WORLD_ROOT_ID, "World", None, 0, true),
            reviewed_node(DISABLED_ROOT_ID, "Disabled Root", None, 1, false),
            reviewed_node(CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true),
        ],
        "",
        "",
        false,
        false,
        "",
    )
}

fn expected_edited_projection() -> ReviewedEditorProjection {
    expected_projection(
        vec![
            reviewed_node(WORLD_ROOT_ID, "World", None, 0, true),
            reviewed_node(DISABLED_ROOT_ID, "Disabled Root", None, 1, true),
            reviewed_node(CAMERA_ID, "Main Camera", Some(WORLD_ROOT_ID), 0, true),
        ],
        CAMERA_ID,
        "Main Camera",
        true,
        true,
        "Set Disabled Root active state",
    )
}

fn expected_projection(
    nodes: Vec<ReviewedNodeProjection>,
    selected_node_id: &str,
    selected_node_name: &str,
    is_world_dirty: bool,
    can_undo: bool,
    undo_label: &str,
) -> ReviewedEditorProjection {
    ReviewedEditorProjection {
        project_name: FIXTURE_NAME.to_owned(),
        nodes,
        selected_node_id: selected_node_id.to_owned(),
        selected_node_name: selected_node_name.to_owned(),
        is_world_dirty,
        is_asset_registry_dirty: false,
        is_project_settings_dirty: false,
        are_scripts_dirty: false,
        is_project_dirty: is_world_dirty,
        can_save_world: true,
        can_undo,
        can_redo: false,
        undo_label: undo_label.to_owned(),
        redo_label: String::new(),
    }
}

fn reviewed_node(
    node: &str,
    name: &str,
    parent: Option<&str>,
    sibling_index: i64,
    is_active: bool,
) -> ReviewedNodeProjection {
    ReviewedNodeProjection {
        node: node.to_owned(),
        name: name.to_owned(),
        parent: parent.map(str::to_owned),
        sibling_index,
        is_active,
    }
}

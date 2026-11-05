use super::*;
use std::fs;

mod route_threading_parity;

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

// Opening a project imports whatever its store is missing, so a test that
// pointed at `samples/` directly would write generations into the checked-in
// sample and leave the working tree dirty.
pub(crate) fn sample_project_copy(sample: &str) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join(sample);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples")
        .join(sample);
    copy_dir_all(&fixture, &project);
    (temp, project)
}

fn scaffold_project_copy() -> (tempfile::TempDir, PathBuf) {
    sample_project_copy("sample-3d-minimal")
}

fn enable_new_subsystem_packages(project: &Path) {
    let manifest_path = project.join("acacia.toml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let render3d_entry = "  \"acacia-rendering3d\",\n";
    assert!(
        manifest.contains(render3d_entry),
        "sample-3d-minimal fixture no longer enables acacia-rendering3d"
    );
    let enabled = format!(
        "{render3d_entry}  \"acacia-terrain3d\",\n  \"acacia-navigation3d\",\n  \"acacia-particles3d\",\n"
    );
    fs::write(
        manifest_path,
        manifest.replacen(render3d_entry, &enabled, 1),
    )
    .unwrap();
}

/// The session every test here drives: built on its own thread, exactly as the
/// `session` and `replay` verbs build it.
fn session_driver(project: Option<&Path>) -> SessionDriver {
    SessionDriver::start(project).unwrap()
}

#[test]
fn an_existing_session_with_the_ipc_play_backend_moves_to_its_owner_thread() {
    let (_host, session) = open_in_process(None).unwrap();
    let before = session.play_status();
    let thread = SessionThread::spawn(move || session).unwrap();
    let handle = thread.handle();
    let after = handle
        .with_session(|session| session.play_status())
        .unwrap();
    assert_eq!(after, before);
    let response = handle.dispatch(EditorHostRequest::new(api::HEADLESS_SNAPSHOT));
    assert!(response.error.is_none(), "snapshot: {response:?}");
    thread.stop().unwrap();
}

fn run_lines(driver: &SessionDriver, requests: &[&str]) -> Vec<Value> {
    let input = requests.join("\n");
    let mut output = Vec::new();
    run_session(driver, input.as_bytes(), &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect()
}

#[test]
fn session_persists_state_across_requests_and_saves_to_disk() {
    let (_temp, project) = scaffold_project_copy();
    let world_file = project.join("assets/worlds/main.acacia");
    assert!(
        !fs::read_to_string(&world_file)
            .unwrap()
            .contains("SessionTestNode")
    );

    let driver = session_driver(None);
    let responses = run_lines(
        &driver,
        &[
            &format!(
                r#"{{"api":"Acacia.Editor.Launcher.Launcher.OpenProject","arguments":{{"path":"{}"}}}}"#,
                project.display()
            ),
            r#"{"api":"Acacia.Editor.World.WorldNodes.CreateNode","arguments":{"options":{"name":"SessionTestNode","dimension":"3d"}}}"#,
            r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
            r#"{"api":"Acacia.Editor.EditorApplication.SaveCurrentWorld","arguments":{}}"#,
        ],
    );

    assert_eq!(responses.len(), 4, "one response per request line");
    // Every request succeeded.
    for response in &responses {
        assert!(response["error"].is_null(), "unexpected error: {response}");
    }

    // The snapshot taken AFTER the create reflects the new node, proving the
    // mutation persisted across requests within one session.
    let nodes = responses[2]["value"]["nodes"].as_array().unwrap();
    assert!(
        nodes.iter().any(|node| node["name"] == "SessionTestNode"),
        "created node missing from later snapshot: {nodes:?}"
    );

    // The save wrote the mutation through to disk.
    let saved = fs::read_to_string(&world_file).unwrap();
    assert!(
        saved.contains("SessionTestNode"),
        "save did not persist node to disk"
    );
}

#[test]
fn session_survives_malformed_lines_and_keeps_going() {
    let driver = session_driver(None);
    let responses = run_lines(
        &driver,
        &[
            "not json at all",
            r#"{"arguments":{}}"#,
            r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        ],
    );

    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0]["error"]["kind"], "InvalidArguments");
    assert_eq!(responses[1]["error"]["kind"], "InvalidArguments");
    // A valid request after bad lines is still served.
    assert!(responses[2]["error"].is_null());
}

#[test]
fn session_log_records_replayable_requests_and_responses() {
    let driver = session_driver(None);
    let mut log = SessionReplayLog::new();
    let mut output = Vec::new();
    run_session_with_log(
        &driver,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#.as_bytes(),
        &mut output,
        Some(&mut log),
    )
    .unwrap();
    driver.stop().unwrap();

    assert_eq!(log.entries.len(), 1);
    assert_eq!(log.entries[0].step, 0);
    assert_eq!(
        log.entries[0].request,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#
    );
    assert_eq!(
        String::from_utf8(output).unwrap().trim(),
        log.entries[0].response
    );

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let replay_driver = session_driver(None);
    let report = replay_driver
        .replay(decoded, SessionReplayOptions::default())
        .unwrap();
    replay_driver.stop().unwrap();
    assert!(report.mismatches.is_empty());

    let json = replay_report_to_json(report);
    assert_eq!(json["replayedSteps"], 1);
    assert_eq!(json["mismatchCount"], 0);
}

/// The whole point of driving the session off-thread: a session logged through
/// the session thread replays clean through another one. Mutating routes cross
/// to the session as messages, queries are answered from the published snapshot
/// on this thread, and a line that is not a request is answered without the
/// session at all -- and every one of those answers has to come back identical
/// when the log is re-driven against a fresh threaded session.
#[test]
fn a_logged_session_replays_clean_against_a_fresh_session_thread() {
    const RELOAD_STATE: &str =
        r#"{"api":"Acacia.Editor.Scripting.ScriptReloadState","arguments":{}}"#;
    let requests = [
        RELOAD_STATE,
        r#"{"api":"Acacia.Editor.Scripting.LockScriptReload","arguments":{}}"#,
        "not a request at all",
        RELOAD_STATE,
        r#"{"api":"Acacia.Editor.Headless.DescribeRoute","arguments":{"api":"Acacia.Editor.Headless.Snapshot"}}"#,
        r#"{"api":"Acacia.Editor.Scripting.UnlockScriptReload","arguments":{}}"#,
        RELOAD_STATE,
    ];

    let driver = session_driver(None);
    let mut log = SessionReplayLog::new();
    let mut output = Vec::new();
    run_session_with_log(
        &driver,
        requests.join("\n").as_bytes(),
        &mut output,
        Some(&mut log),
    )
    .unwrap();
    driver.stop().unwrap();

    let responses = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), requests.len());
    assert_eq!(responses[2]["error"]["kind"], "InvalidArguments");
    for (step, response) in responses.iter().enumerate().filter(|(step, _)| *step != 2) {
        assert!(response["error"].is_null(), "step {step}: {response}");
    }
    // The queries observed the commands that preceded them, across the thread.
    assert_eq!(responses[0]["value"]["locked"], Value::Bool(false));
    assert_eq!(responses[3]["value"]["locked"], Value::Bool(true));
    assert_eq!(responses[6]["value"]["locked"], Value::Bool(false));
    assert_eq!(log.entries.len(), requests.len());

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let replay_driver = session_driver(None);
    let report = replay_driver
        .replay(decoded, SessionReplayOptions::default())
        .unwrap();
    replay_driver.stop().unwrap();

    assert!(
        report.mismatches.is_empty(),
        "replay diverged from the log: {:?}",
        report.mismatches
    );
    assert_eq!(report.replayed_steps, requests.len());
}

/// End-to-end proof that the CLI host injection (Workstream D) surfaces the
/// package subsystem components over the agent JSON-RPC session: build
/// the session exactly as `cmd_editor` does, against a real project, create an
/// entity, and confirm terrain / navigation / particle components are
/// attachable. Without the project's component manifest, this list is empty.
#[test]
fn agent_session_lists_new_subsystem_components_as_attachable() {
    let (_temp, project) = scaffold_project_copy();
    enable_new_subsystem_packages(&project);
    // `start` resolves the manifest for the project and opens it, so the
    // session is already where `acacia editor --project ... session` leaves it.
    let driver = session_driver(Some(&project));

    let responses = run_lines(
        &driver,
        &[
            r#"{"api":"Acacia.Editor.World.WorldNodes.CreateNode","arguments":{"options":{"name":"AttachProbe","dimension":"3d"}}}"#,
        ],
    );
    assert!(
        responses[0]["error"].is_null(),
        "create node: {}",
        responses[0]
    );
    let node_id = responses[0]["value"]
        .as_str()
        .expect("CreateNode returns the new node id");

    let attach = run_lines(
        &driver,
        &[&format!(
            r#"{{"api":"Acacia.Editor.Inspection.Inspector.GetAttachableComponents","arguments":{{"node":"{node_id}"}}}}"#
        )],
    );
    assert!(attach[0]["error"].is_null(), "attachable: {}", attach[0]);
    let keys: Vec<String> = attach[0]["value"]
        .as_array()
        .expect("GetAttachableComponents returns a list")
        .iter()
        .filter_map(|schema| {
            schema["componentType"]["stableId"]
                .as_str()
                .map(str::to_string)
        })
        .collect();
    for expected in [
        "acacia.terrain.Terrain3D",
        "acacia.navigation3d.NavMeshAgent3D",
        "acacia.particles3d.CpuParticleSystem3D",
        "acacia.particles3d.GpuParticleSystem3D",
    ] {
        assert!(
            keys.iter().any(|key| key == expected),
            "agent session: `{expected}` is not attachable; got {keys:?}"
        );
    }
}

/// End-to-end proof of the navigation authoring route (Workstream E): the
/// CLI's runtime backend bakes a navmesh from agent-supplied geometry and
/// returns usable mesh stats over the JSON-RPC wire, with no GPU, no play
/// session, and no CoreCLR.
#[test]
fn agent_session_bakes_navmesh_from_geometry() {
    let driver = session_driver(None);

    // A 20x20 ground quad on the Y=0 plane (two triangles), wound so the
    // face normals point up (+Y) and the surface is walkable.
    let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[-10.0,0.0,-10.0,10.0,0.0,-10.0,10.0,0.0,10.0,-10.0,0.0,10.0],"indices":[0,2,1,0,3,2]}}"#;
    let responses = run_lines(&driver, &[request]);

    assert!(
        responses[0]["error"].is_null(),
        "bake error: {}",
        responses[0]
    );
    let value = &responses[0]["value"]["result"];
    let polygons = value["polygonCount"]
        .as_u64()
        .expect("polygonCount present");
    assert!(
        polygons >= 1,
        "expected at least one navmesh polygon; got {value}"
    );
    assert!(
        value["vertexCount"].as_u64().expect("vertexCount present") >= 3,
        "expected baked vertices; got {value}"
    );
    assert_eq!(
        value["boundsMin"].as_array().expect("boundsMin").len(),
        3,
        "boundsMin should be a 3-vector"
    );
}

/// Malformed geometry is rejected with a clear error rather than panicking.
#[test]
fn navmesh_bake_rejects_malformed_geometry() {
    let driver = session_driver(None);

    // 'vertices' length not a multiple of 3.
    let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[0.0,0.0],"indices":[0,1,2]}}"#;
    let responses = run_lines(&driver, &[request]);
    assert!(
        !responses[0]["error"].is_null(),
        "expected an error for malformed vertices; got {}",
        responses[0]
    );
}

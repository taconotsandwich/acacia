use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

/// Hosts load the managed editor on the pinned SDK, so the first one started
/// would spend its command's budget downloading it.
fn prepare_pinned_dotnet_sdk() {
    static PREPARED: std::sync::Once = std::sync::Once::new();
    PREPARED.call_once(|| {
        acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
            .expect("prepare pinned .NET SDK for headless sessions");
    });
}

fn run(project: &Path, arguments: &[&str]) -> Output {
    prepare_pinned_dotnet_sdk();
    let stdout = tempfile::tempfile().unwrap();
    let stderr = tempfile::tempfile().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_acacia"))
        .current_dir(project)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().unwrap())
        .stderr(stderr.try_clone().unwrap())
        .spawn()
        .unwrap();
    if child
        .wait_timeout(Duration::from_secs(45))
        .unwrap()
        .is_none()
    {
        child.kill().unwrap();
        child.wait().unwrap();
        panic!("CLI timed out: {arguments:?}");
    }
    use std::io::{Read, Seek};
    let mut stdout = stdout;
    let mut stderr = stderr;
    stdout.rewind().unwrap();
    stderr.rewind().unwrap();
    let mut output = Output {
        status: child.wait().unwrap(),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    stdout.read_to_end(&mut output.stdout).unwrap();
    stderr.read_to_end(&mut output.stderr).unwrap();
    output
}

fn success(project: &Path, arguments: &[&str]) -> Value {
    let output = run(project, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

struct Session<'a> {
    project: &'a Path,
    id: String,
    socket: String,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = run(
            self.project,
            &[
                "editor",
                "headless",
                "--session",
                &self.id,
                "run",
                "session.stop",
            ],
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while Path::new(&self.socket).exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn persistent_headless_session_keeps_edits_and_ephemeral_authoring_is_independent() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'agentic-fixture'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    fs::create_dir(project.join("assets")).unwrap();
    let started = success(project, &["editor", "headless", "run", "session.start"]);
    let session = Session {
        project,
        id: started["session"].as_str().unwrap().into(),
        socket: started["socket"].as_str().unwrap().into(),
    };
    assert_eq!(started["mode"], "headless");
    let record = project.join(format!(".acacia/editor/sessions/{}.json", session.id));
    assert!(record.exists());
    let create = "Acacia.Editor.World.WorldNodes.CreateNode";
    let snapshot = "Acacia.Editor.Headless.Snapshot";
    let new_world = "Acacia.Editor.World.WorldDocument.New";
    let batch = json!([{"operation":new_world},{"operation":create,"args":{"options":{"name":"Kept in session","dimension":"general"}}}]).to_string();
    success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "run",
            "--batch",
            &batch,
        ],
    );
    let state = success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "run",
            snapshot,
        ],
    );
    assert!(
        state["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
    let ephemeral = success(project, &["editor", "headless", "run", snapshot]);
    assert!(
        !ephemeral["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
    let wrong_mode = run(
        project,
        &["editor", "live", "--socket", &session.socket, "list"],
    );
    assert!(!wrong_mode.status.success());
    assert!(String::from_utf8_lossy(&wrong_mode.stderr).contains("Expected a live host"));
    let occupied = run(
        project,
        &[
            "editor",
            "headless",
            "--socket",
            &session.socket,
            "run",
            "session.start",
        ],
    );
    assert!(!occupied.status.success());
    let schema = success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "list",
            create,
            "--schema",
        ],
    );
    assert_eq!(schema["tools"][0]["inputSchema"]["type"], "object");
    let events = success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "stream",
            "operation.completed",
            "--once",
        ],
    );
    assert!(!events["events"].as_array().unwrap().is_empty());
    let detached = success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "run",
            snapshot,
            "--detach",
        ],
    );
    let id = detached["jobId"].as_str().unwrap();
    let observed = success(
        project,
        &[
            "editor",
            "headless",
            "--session",
            &session.id,
            "stream",
            "job.completed",
            "--job-id",
            id,
            "--once",
        ],
    );
    assert_eq!(observed["job"]["status"], "succeeded");
    assert!(observed["job"]["result"]["value"]["nodes"].is_array());
    let found = success(
        project,
        &["editor", "headless", "run", snapshot, "--detach"],
    );
    assert!(found["jobId"].as_str().unwrap().starts_with(&session.id));
    let socket = session.socket.clone();
    drop(session);
    assert!(!Path::new(&socket).exists());
    assert!(!record.exists());
}

fn project_fixture(project: &Path) {
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'agentic-fixture'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    fs::create_dir(project.join("assets")).unwrap();
}

#[test]
fn a_detached_run_starts_a_session_that_stops_itself_when_idle() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let snapshot = "Acacia.Editor.Headless.Snapshot";
    let detached = [
        "editor",
        "headless",
        "run",
        snapshot,
        "--detach",
        "--idle-timeout",
        "5",
    ];

    let first = run(project, &detached);
    assert!(first.status.success(), "{first:?}");
    assert!(String::from_utf8_lossy(&first.stderr).contains("Started headless session"));
    let first: Value = serde_json::from_slice(&first.stdout).unwrap();
    let id = first["jobId"].as_str().unwrap();
    let (session, _) = id.rsplit_once(':').unwrap();
    let record = project.join(format!(".acacia/editor/sessions/{session}.json"));
    assert!(record.exists());

    let second = run(project, &detached);
    assert!(second.status.success(), "{second:?}");
    assert!(
        !String::from_utf8_lossy(&second.stderr).contains("Started"),
        "a second run started a session of its own"
    );
    let second: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert!(second["jobId"].as_str().unwrap().starts_with(session));

    // Naming a session is asking for that one, so missing is an error.
    let missing = run(
        project,
        &[
            "editor",
            "headless",
            "--session",
            "00000000-0000-0000-0000-000000000000",
            "run",
            snapshot,
            "--detach",
        ],
    );
    assert!(!missing.status.success());

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while record.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the session never stopped itself"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // Its results stay readable after it has gone.
    let observed = success(
        project,
        &[
            "editor",
            "headless",
            "stream",
            "job.completed",
            "--job-id",
            id,
            "--once",
        ],
    );
    assert_eq!(observed["job"]["status"], "succeeded");
}

#[test]
fn only_a_session_this_command_starts_takes_an_idle_timeout() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let output = run(
        project,
        &[
            "editor",
            "headless",
            "run",
            "session.status",
            "--idle-timeout",
            "5",
        ],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--idle-timeout"));
}

const CREATE_NODE: &str = "Acacia.Editor.World.WorldNodes.CreateNode";
const SET_ENABLED: &str = "Acacia.Editor.World.WorldNodes.SetEnabled";

fn create_step(name: &str) -> Value {
    json!({"operation":CREATE_NODE,"args":{"options":{"name":name,"dimension":"general"}}})
}

/// Everything an agent does to build a world, through the binary, with no window
/// anywhere: start a session, ask if it is ready, edit, take back a failed batch,
/// refuse an edit based on an old read, save, stop, and read the results after.
#[test]
fn a_world_is_authored_end_to_end_without_a_window() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let started = success(project, &["editor", "headless", "run", "session.start"]);
    let session = Session {
        project,
        id: started["session"].as_str().unwrap().into(),
        socket: started["socket"].as_str().unwrap().into(),
    };
    let on_session = |arguments: &[&str]| {
        let mut all = vec!["editor", "headless", "--session", &session.id];
        all.extend_from_slice(arguments);
        run(project, &all)
    };
    let read = |arguments: &[&str]| -> Value {
        let output = on_session(arguments);
        assert!(
            output.status.success(),
            "{arguments:?}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let node_names = || -> Vec<String> {
        read(&["run", "Acacia.Editor.Headless.Snapshot"])["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["name"].as_str().unwrap().to_owned())
            .collect()
    };

    let status = read(&["run", "session.status"]);
    assert_eq!(status["status"], "succeeded", "{status}");
    assert_eq!(status["result"]["value"]["projectOpen"], true, "{status}");
    assert_eq!(status["result"]["value"]["mode"], "headless", "{status}");

    let world_path = "assets/worlds/main.acacia";
    fs::create_dir(project.join("assets/worlds")).unwrap();
    let batch = json!([
        {"operation":"Acacia.Editor.World.WorldDocument.New","args":{"path":world_path}},
        create_step("Ground")
    ])
    .to_string();
    let built = read(&["run", "--batch", &batch]);
    let world_id = built["result"]["results"][0]["value"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no world id in {built}"))
        .to_owned();
    assert!(node_names().contains(&"Ground".to_owned()));

    let failing = json!([
        create_step("Rolled back"),
        {"operation":SET_ENABLED,"args":{"node":"00000000-0000-0000-0000-000000000000","enabled":true}}
    ])
    .to_string();
    let refused = on_session(&["run", "--batch", &failing, "--atomic"]);
    assert!(!refused.status.success());
    let answer = String::from_utf8_lossy(&refused.stdout);
    assert!(answer.contains("rolled back"), "{answer}");
    assert!(!node_names().contains(&"Rolled back".to_owned()));

    // The revision is sampled as the session thread comes around, so read until
    // it holds still rather than racing the end of the last edit.
    let revision = || -> u64 {
        let mut last = u64::MAX;
        loop {
            let current = read(&["run", "session.status"])["result"]["value"]["worldRevision"]
                .as_u64()
                .unwrap();
            if current == last {
                return current;
            }
            last = current;
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let current = revision();
    let args = |name: &str| create_step(name)["args"].to_string();
    let stale = on_session(&[
        "run",
        CREATE_NODE,
        "--args",
        &args("Stale"),
        "--expect-revision",
        &(current + 1).to_string(),
    ]);
    assert!(!stale.status.success());
    let answer = String::from_utf8_lossy(&stale.stdout);
    assert!(answer.contains("conflict"), "{answer}");
    assert!(!node_names().contains(&"Stale".to_owned()));
    let fresh = read(&[
        "run",
        CREATE_NODE,
        "--args",
        &args("Fresh"),
        "--expect-revision",
        &current.to_string(),
    ]);
    let fresh_job = fresh["jobId"].as_str().unwrap().to_owned();

    // Cancelling answers with the job's state at once rather than waiting on it.
    let cancel_args = json!({"jobId":fresh_job}).to_string();
    let cancelled = read(&["run", "jobs.cancel", "--args", &cancel_args]);
    assert_eq!(cancelled["status"], "succeeded", "{cancelled}");

    let save_args = json!({"id":world_id}).to_string();
    read(&[
        "run",
        "Acacia.Editor.World.WorldDocument.Save",
        "--args",
        &save_args,
    ]);
    let saved = fs::read_to_string(project.join(world_path)).unwrap();
    assert!(
        saved.contains("Ground") && saved.contains("Fresh"),
        "{saved}"
    );
    assert!(!saved.contains("Rolled back") && !saved.contains("Stale"));

    drop(session);
    let afterwards = success(
        project,
        &[
            "editor",
            "headless",
            "stream",
            "job.completed",
            "--job-id",
            &fresh_job,
            "--once",
        ],
    );
    assert_eq!(afterwards["job"]["status"], "succeeded", "{afterwards}");
}

/// A bake answers with a job and carries on elsewhere. A temporary session lasts
/// only as long as its command, so the command has to wait for the bake itself,
/// not for its acknowledgement, or the session would take the bake down with it.
/// The bake route comes with the navigation package's editor.
#[cfg(feature = "acacia-navigation3d")]
#[test]
fn a_temporary_session_stays_up_until_a_job_has_really_finished() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'agentic-fixture'\n[engine.packages]\nenabled = ['acacia-navigation3d']\n",
    )
    .unwrap();
    fs::create_dir(project.join("assets")).unwrap();
    let quad = json!({
        "vertices":[-10.0,0.0,-10.0,10.0,0.0,-10.0,10.0,0.0,10.0,-10.0,0.0,10.0],
        "indices":[0,2,1,0,3,2]
    })
    .to_string();
    let baked = success(
        project,
        &[
            "editor",
            "headless",
            "run",
            "Acacia.Editor.Authoring.Navigation.Bake",
            "--args",
            &quad,
        ],
    );
    assert_eq!(baked["status"], "succeeded", "{baked}");
    let report = &baked["result"]["value"]["result"];
    assert!(report["polygonCount"].as_u64().unwrap() >= 1, "{baked}");
    let registered = project.join(".acacia/editor/sessions");
    assert!(
        fs::read_dir(&registered).is_ok_and(|mut entries| !entries.any(|entry| entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|extension| extension == "json"))),
        "the temporary session is still registered"
    );
}

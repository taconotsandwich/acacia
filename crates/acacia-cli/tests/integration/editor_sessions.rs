use acacia_file_lock::{FileLock, TryLockError};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use wait_timeout::ChildExt;

#[cfg(feature = "acacia-agent")]
mod agent_routes;
#[cfg(all(feature = "acacia-agent", feature = "acacia-navigation3d"))]
mod agent_tasks;
mod any_route;
#[cfg(feature = "build")]
mod project_routes;
mod reviewed;
mod routing;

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
    run_command(
        Command::new(env!("CARGO_BIN_EXE_acacia")).current_dir(project),
        arguments,
    )
}

fn run_command(command: &mut Command, arguments: &[&str]) -> Output {
    prepare_pinned_dotnet_sdk();
    let stdout = tempfile::tempfile().unwrap();
    let stderr = tempfile::tempfile().unwrap();
    let mut child = command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().unwrap())
        .stderr(stderr.try_clone().unwrap())
        .spawn()
        .unwrap();
    if child.wait_timeout(Duration::from_secs(45)).unwrap().is_none() {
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

const EDITOR_DIR: &str = ".acacia/editor";
const EDITOR_LOCK: &str = ".acacia/editor/editor.lock";
const EDITOR_RECORD: &str = ".acacia/editor/editor.json";

/// The record of the editor that has `project` open, null in the instants it
/// has none, or `None` when no process holds the project's lock.
fn open_editor(project: &Path) -> Option<Value> {
    let lock = match fs::File::open(project.join(EDITOR_LOCK)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        lock => lock.unwrap(),
    };
    match FileLock::try_lock_shared(lock) {
        Ok(_) => None,
        Err(TryLockError::WouldBlock(_)) => Some(
            fs::read(project.join(EDITOR_RECORD))
                .map(|record| serde_json::from_slice(&record).unwrap())
                .unwrap_or_default(),
        ),
        Err(TryLockError::IO(error)) => panic!("{error}"),
    }
}

struct Session<'a> {
    project: &'a Path,
    socket: String,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = run(self.project, &["editor", "headless", "run", "session.stop"]);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while Path::new(&self.socket).exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn a_persistent_headless_session_keeps_its_edits_and_the_project_to_itself() {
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
        socket: started["socket"].as_str().unwrap().into(),
    };
    assert_eq!(started["mode"], "headless");
    let pid = &started["pid"];
    assert_eq!(
        open_editor(project),
        Some(json!({
            "pid": pid,
            "mode": "headless",
            "endpoint": { "session": started["session"], "socket": session.socket },
        }))
    );
    let create = "Acacia.Editor.Session.WorldNodes.CreateNode";
    let snapshot = "Acacia.Editor.Session.Snapshot";
    let new_world = "Acacia.Editor.Session.WorldDocument.New";
    let batch = json!([{"operation":new_world},{"operation":create,"args":{"options":{"name":"Kept in session","dimension":"general"}}}]).to_string();
    success(project, &["editor", "headless", "run", "--batch", &batch]);
    let state = success(project, &["editor", "headless", "run", snapshot]);
    assert!(
        state["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
    let second = run(project, &["editor", "headless", "run", "session.start"]);
    assert!(!second.status.success());
    let stderr = String::from_utf8(second.stderr).unwrap();
    assert!(
        stderr.contains(&format!("already open in the headless editor with process id {pid}")),
        "{stderr}"
    );
    for live in [
        vec!["editor", "live", "run", "Acacia.Editor.Session.Status"],
        vec![
            "editor",
            "live",
            "--socket",
            &session.socket,
            "run",
            "Acacia.Editor.Session.Status",
        ],
    ] {
        let status = success(project, &live);
        assert_eq!(status["result"]["value"]["session"], started["session"], "{live:?}");
    }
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
    let schema = success(project, &["editor", "headless", "list", create, "--schema"]);
    assert_eq!(schema["tools"][0]["inputSchema"]["type"], "object");
    let events = success(
        project,
        &["editor", "headless", "stream", "operation.completed", "--once"],
    );
    assert!(!events["events"].as_array().unwrap().is_empty());
    let detached = success(project, &["editor", "headless", "run", snapshot, "--detach"]);
    let id = detached["jobId"].as_str().unwrap();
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
    assert!(observed["job"]["result"]["value"]["nodes"].is_array());
    let found = success(project, &["editor", "headless", "run", snapshot, "--detach"]);
    assert!(
        found["jobId"]
            .as_str()
            .unwrap()
            .starts_with(started["session"].as_str().unwrap())
    );
    let socket = session.socket.clone();
    drop(session);
    assert!(!Path::new(&socket).exists());
    assert_eq!(open_editor(project), None);
    let fresh = success(project, &["editor", "headless", "run", snapshot]);
    assert!(
        !fresh["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
    assert_eq!(open_editor(project), None);
}

/// Stand in for the windowed editor that has `project` open, by holding its lock
/// beside the record such an editor writes.
fn windowed_editor(project: &Path, endpoint: Value) -> (FileLock, Value) {
    fs::create_dir_all(project.join(EDITOR_DIR)).unwrap();
    let window = FileLock::try_lock(fs::File::create(project.join(EDITOR_LOCK)).unwrap()).unwrap();
    let record = json!({ "pid": 4242, "mode": "live", "endpoint": endpoint });
    fs::write(project.join(EDITOR_RECORD), record.to_string()).unwrap();
    (window, record)
}

/// A stand-in for the windowed editor of a project that answers on its socket.
struct Window {
    _lock: FileLock,
    received: Arc<Mutex<Vec<Value>>>,
}

impl Window {
    /// Open `project`, and answer each run with a job that succeeded with what
    /// `value` makes of the run's arguments.
    fn open(project: &Path, value: fn(&Value) -> Value) -> Self {
        let socket = project.join("window.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let registration = json!({ "session": "window", "mode": "live", "project": project });
        let received = Arc::new(Mutex::new(Vec::new()));
        let requests = received.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut line = String::new();
                while stream.read_line(&mut line).unwrap() > 0 {
                    let mut request: Value = serde_json::from_str(&line).unwrap();
                    line.clear();
                    let run = request["arguments"].take();
                    // A client that does not know the session yet names none.
                    let value = if request["target"].is_null() {
                        registration.clone()
                    } else {
                        value(&run)
                    };
                    requests.lock().unwrap().push(run);
                    let job = json!({
                        "jobId": "window:1",
                        "label": "Fixture",
                        "status": "succeeded",
                        "progressPercent": 100,
                        "message": "",
                        "cancellationRequested": false,
                        "result": { "value": value }
                    });
                    let reply = json!({ "value": job, "error": null, "message": "", "refreshHints": [] });
                    writeln!(stream.get_mut(), "{reply}").unwrap();
                }
            }
        });
        let (lock, _) = windowed_editor(project, json!({ "session": "window", "socket": socket }));
        Self { _lock: lock, received }
    }

    /// The arguments of every run so far, the questions which session this is
    /// among them.
    fn received(&self) -> Vec<Value> {
        self.received.lock().unwrap().clone()
    }
}

#[test]
fn headless_hosts_refuse_a_project_that_a_windowed_editor_has_open() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let (window, record) = windowed_editor(project, Value::Null);
    let named = "already open in the windowed editor with process id 4242";
    let snapshot = "Acacia.Editor.Session.Snapshot";
    let host_socket = project.join("host.sock").display().to_string();
    let project_path = project.display().to_string();
    for headless in [
        vec!["editor", "headless", "run", snapshot],
        vec!["editor", "headless", "run", "session.start"],
        vec!["editor", "headless", "run", snapshot, "--detach"],
        vec![
            "internal",
            "editor-host",
            "--project",
            &project_path,
            "--socket",
            &host_socket,
        ],
    ] {
        let refused = run(project, &headless);
        assert!(!refused.status.success(), "{headless:?}");
        let stderr = String::from_utf8(refused.stderr).unwrap();
        assert!(stderr.contains(named), "{headless:?}: {stderr}");
    }
    assert_eq!(open_editor(project), Some(record));

    drop(window);
    success(project, &["editor", "headless", "run", snapshot]);
}

#[test]
fn commands_reach_a_windowed_editor_from_its_project_and_never_stop_it() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let window = Window::open(project, |_| Value::Null);

    let status = ["run", "Acacia.Editor.Session.Status"];
    for command in [
        [&["editor", "live"], &status[..]].concat(),
        [&["editor", "headless"], &status[..]].concat(),
        [&["editor", "headless"], &status[..], &["--detach"]].concat(),
    ] {
        assert_eq!(success(project, &command)["jobId"], "window:1", "{command:?}");
    }
    let refused = run(project, &["editor", "headless", "run", "session.stop"]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8(refused.stderr).unwrap();
    assert!(stderr.contains("session.stop stops a headless session"), "{stderr}");
    let received = window.received();
    assert!(
        received
            .iter()
            .all(|run| run["operation"] == "Acacia.Editor.Session.Status"),
        "{received:?}"
    );
}

/// The job that starts an editor ends once that editor answers. The editor then
/// outlives the one it was started from.
#[test]
fn an_editor_starts_the_headless_editor_of_another_project() {
    let temp = tempfile::tempdir().unwrap();
    let [near, far] = ["near", "far"].map(|name| {
        let project = temp.path().join(name);
        fs::create_dir(&project).unwrap();
        project_fixture(&project);
        project.canonicalize().unwrap()
    });
    let arguments = json!({ "project": far, "headless": true }).to_string();
    let start = [
        "editor",
        "headless",
        "run",
        "Acacia.Launcher.Editor.Start",
        "--args",
        &arguments,
    ];

    let job = success(&near, &start);
    let started = &job["result"]["value"];
    let _session = Session {
        project: &far,
        socket: started["socket"].as_str().unwrap_or_else(|| panic!("{job}")).into(),
    };
    assert_eq!(open_editor(&near), None);

    let schema = success(&far, &["editor", "headless", "list", CREATE_NODE, "--schema"]);
    assert_eq!(schema["tools"][0]["name"], CREATE_NODE);
    let endpoint = json!({ "session": started["session"], "socket": started["socket"] });
    assert_eq!(
        open_editor(&far),
        Some(json!({ "pid": started["pid"], "mode": started["mode"], "endpoint": endpoint }))
    );
    assert_eq!(started["mode"], "headless");
    assert_eq!(started["project"], json!(far));

    let second = run(&near, &start);
    assert!(!second.status.success());
    let answer = String::from_utf8(second.stdout).unwrap();
    let named = format!("already open in the headless editor with process id {}", started["pid"]);
    assert!(answer.contains(&named), "{answer}");
    assert_eq!(open_editor(&far).unwrap()["pid"], started["pid"]);
}

#[test]
fn killing_a_session_frees_its_project_whatever_its_record_says() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let started = success(project, &["editor", "headless", "run", "session.start"]);
    let killed = Command::new("kill")
        .args(["-9", &started["pid"].to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while open_editor(project).is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "the dead session still holds the lock"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    let left_behind: Value = serde_json::from_slice(&fs::read(project.join(EDITOR_RECORD)).unwrap()).unwrap();
    assert_eq!(left_behind["pid"], started["pid"]);
    let live = run(project, &["editor", "live", "list"]);
    assert!(!live.status.success());
    let stderr = String::from_utf8_lossy(&live.stderr);
    assert!(stderr.contains("No editor has project"), "{stderr}");

    let again = success(project, &["editor", "headless", "run", "session.start"]);
    assert_eq!(open_editor(project).unwrap()["pid"], again["pid"]);
    drop(Session {
        project,
        socket: again["socket"].as_str().unwrap().into(),
    });
    assert_eq!(open_editor(project), None);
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
    let snapshot = "Acacia.Editor.Session.Snapshot";
    let detached = ["editor", "headless", "run", snapshot, "--detach", "--idle-timeout", "5"];

    let first = run(project, &detached);
    assert!(first.status.success(), "{first:?}");
    assert!(String::from_utf8_lossy(&first.stderr).contains("Started headless session"));
    let first: Value = serde_json::from_slice(&first.stdout).unwrap();
    let id = first["jobId"].as_str().unwrap();
    let (session, _) = id.rsplit_once(':').unwrap();
    assert_eq!(open_editor(project).unwrap()["endpoint"]["session"], session);

    let second = run(project, &detached);
    assert!(second.status.success(), "{second:?}");
    assert!(
        !String::from_utf8_lossy(&second.stderr).contains("Started"),
        "a second run started a session of its own"
    );
    let second: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert!(second["jobId"].as_str().unwrap().starts_with(session));

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while open_editor(project).is_some() {
        assert!(std::time::Instant::now() < deadline, "the session never stopped itself");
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
            "Acacia.Editor.Session.Status",
            "--idle-timeout",
            "5",
        ],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--idle-timeout"));
}

const CREATE_NODE: &str = "Acacia.Editor.Session.WorldNodes.CreateNode";
const SET_ENABLED: &str = "Acacia.Editor.Session.WorldNodes.SetEnabled";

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
        socket: started["socket"].as_str().unwrap().into(),
    };
    let on_session = |arguments: &[&str]| {
        let mut all = vec!["editor", "headless"];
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
        read(&["run", "Acacia.Editor.Session.Snapshot"])["result"]["value"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["name"].as_str().unwrap().to_owned())
            .collect()
    };

    let status = read(&["run", "Acacia.Editor.Session.Status"]);
    assert_eq!(status["status"], "succeeded", "{status}");
    assert_eq!(status["result"]["value"]["projectOpen"], true, "{status}");
    assert_eq!(status["result"]["value"]["mode"], "headless", "{status}");

    let world_path = "assets/worlds/main.acacia";
    fs::create_dir(project.join("assets/worlds")).unwrap();
    let batch = json!([
        {"operation":"Acacia.Editor.Session.WorldDocument.New","args":{"path":world_path}},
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
            let current = read(&["run", "Acacia.Editor.Session.Status"])["result"]["value"]["worldRevision"]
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
    let cancelled = read(&["run", "Acacia.Editor.Session.Jobs.Cancel", "--args", &cancel_args]);
    assert_eq!(cancelled["status"], "succeeded", "{cancelled}");

    let save_args = json!({"id":world_id}).to_string();
    read(&["run", "Acacia.Editor.Session.WorldDocument.Save", "--args", &save_args]);
    let saved = fs::read_to_string(project.join(world_path)).unwrap();
    assert!(saved.contains("Ground") && saved.contains("Fresh"), "{saved}");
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
            "Acacia.Editor.Session.Navigation.Bake",
            "--args",
            &quad,
        ],
    );
    assert_eq!(baked["status"], "succeeded", "{baked}");
    let report = &baked["result"]["value"];
    assert!(report["polygonCount"].as_u64().unwrap() >= 1, "{baked}");
    assert_eq!(
        open_editor(project),
        None,
        "the temporary session still has the project open"
    );
}

fn run_default_log(project: &Path, arguments: &[&str]) -> Output {
    prepare_pinned_dotnet_sdk();
    let stdout = tempfile::tempfile().unwrap();
    let stderr = tempfile::tempfile().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_acacia"))
        .current_dir(project)
        .env_remove("RUST_LOG")
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().unwrap())
        .stderr(stderr.try_clone().unwrap())
        .spawn()
        .unwrap();
    if child.wait_timeout(Duration::from_secs(45)).unwrap().is_none() {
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

#[test]
fn headless_runs_and_batches_print_warnings_on_stderr_while_stdout_stays_json() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    fs::create_dir_all(project.join(".acacia/editor")).unwrap();
    fs::write(project.join(".acacia/editor/jobs"), b"blocker").unwrap();

    let snapshot = "Acacia.Editor.Session.Snapshot";
    let single = run_default_log(project, &["editor", "headless", "run", snapshot]);
    let single_stdout = String::from_utf8(single.stdout).unwrap();
    let single_stderr = String::from_utf8(single.stderr).unwrap();
    assert!(
        single.status.success(),
        "stdout: {single_stdout}\nstderr: {single_stderr}"
    );
    let parsed: Value = serde_json::from_str(&single_stdout).expect("single stdout parses as JSON");
    assert_eq!(parsed["status"], "succeeded", "{parsed}");
    assert!(
        single_stderr.contains("Cannot record a job"),
        "expected warning on stderr: {single_stderr}"
    );
    assert!(
        !single_stderr.contains("\x1b["),
        "piped stderr should not emit ANSI: {single_stderr}"
    );

    let console_get = "Acacia.Editor.Session.Console.GetEntries";
    let batch = json!([
        {"operation": snapshot},
        {"operation": console_get}
    ])
    .to_string();
    let batch_output = run_default_log(project, &["editor", "headless", "run", "--batch", &batch]);
    let batch_stdout = String::from_utf8(batch_output.stdout).unwrap();
    let batch_stderr = String::from_utf8(batch_output.stderr).unwrap();
    assert!(
        batch_output.status.success(),
        "stdout: {batch_stdout}\nstderr: {batch_stderr}"
    );
    let parsed_batch: Value = serde_json::from_str(&batch_stdout).expect("batch stdout parses as JSON");
    assert_eq!(parsed_batch["status"], "succeeded", "{parsed_batch}");
    assert!(
        batch_stderr.contains("Cannot record a job"),
        "expected batch warning on stderr: {batch_stderr}"
    );
    let entries = parsed_batch["result"]["results"][1]["value"]
        .as_array()
        .expect("console entries array");
    assert!(
        entries.iter().any(|entry| {
            entry["level"] == "Warn"
                && entry["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("Cannot record a job"))
        }),
        "tracing warning missing from headless batch console entries: {entries:?}"
    );
}

#[test]
fn persistent_session_log_is_named_after_host_pid_and_captures_warnings_and_console_entries() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);

    let start_output = run_default_log(project, &["editor", "headless", "run", "session.start"]);
    let start_stdout = String::from_utf8(start_output.stdout).unwrap();
    let start_stderr = String::from_utf8(start_output.stderr).unwrap();
    assert!(
        start_output.status.success(),
        "stdout: {start_stdout}\nstderr: {start_stderr}"
    );
    let started: Value = serde_json::from_str(&start_stdout).unwrap();
    let host_pid = started["pid"].as_u64().expect("session.start reports host pid");
    let session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };

    let logs = project.join(EDITOR_DIR);
    let expected_log = logs.join(format!("host-{host_pid}.log"));
    assert!(
        expected_log.exists(),
        "expected host log at {}, found: {:?}",
        expected_log.display(),
        fs::read_dir(&logs)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>()
    );
    let host_logs: Vec<_> = fs::read_dir(&logs)
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            (name.starts_with("host-") && name.ends_with(".log")).then_some(name)
        })
        .collect();
    assert_eq!(host_logs, vec![format!("host-{host_pid}.log")]);

    fs::write(project.join(".acacia/editor/jobs"), b"blocker").unwrap();
    let snapshot = success(
        project,
        &["editor", "headless", "run", "Acacia.Editor.Session.Snapshot"],
    );
    assert_eq!(snapshot["status"], "succeeded", "{snapshot}");

    let console = success(
        project,
        &["editor", "headless", "run", "Acacia.Editor.Session.Console.GetEntries"],
    );
    let entries = console["result"]["value"].as_array().expect("console entries");
    assert!(
        entries.iter().any(|entry| {
            entry["level"] == "Warn"
                && entry["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("Cannot record a job"))
        }),
        "tracing warning missing from persistent session console entries: {entries:?}"
    );

    drop(session);
    let host_log = fs::read_to_string(&expected_log).unwrap();
    assert!(
        host_log.contains("editor host startup settled"),
        "expected info startup log in {}: {host_log}",
        expected_log.display()
    );
    assert!(
        host_log.contains("Cannot record a job"),
        "expected warning in {}: {host_log}",
        expected_log.display()
    );
}

use acacia_editor_protocol::routes::api;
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

use routing::job_in_editor;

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

/// What a command told, on standard output and standard error.
fn told(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The JSON lines a command that succeeded printed, as `acacia stream` does.
fn lines_of(project: &Path, arguments: &[&str]) -> Vec<Value> {
    let output = run(project, arguments);
    assert!(output.status.success(), "{arguments:?}: {}", told(&output));
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The arguments of the route that starts a headless editor on `project`, which
/// stops itself after `idle_timeout` seconds with nothing to do when that is given.
fn start_arguments(project: &Path, idle_timeout: Option<u64>) -> String {
    let mut arguments = json!({"project": project.canonicalize().unwrap(), "headless": true});
    if let Some(seconds) = idle_timeout {
        arguments["idleTimeoutSeconds"] = json!(seconds);
    }
    arguments.to_string()
}

fn try_start_editor(project: &Path) -> Output {
    run(
        project,
        &[
            "run",
            api::LAUNCHER_EDITOR_START,
            "--args",
            &start_arguments(project, None),
        ],
    )
}

/// Start the headless editor of `project`, and answer where it is.
fn start_editor(project: &Path) -> Value {
    let output = try_start_editor(project);
    assert!(output.status.success(), "{}", told(&output));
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
        let _ = run(self.project, &["run", api::EDITOR_SESSION_CLOSE]);
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while (Path::new(&self.socket).exists() || open_editor(self.project).is_some())
            && std::time::Instant::now() < deadline
        {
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
    let started = start_editor(project);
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
    success(project, &["run", "--batch", &batch]);
    let state = success(project, &["run", snapshot]);
    assert!(
        state["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
    let second = try_start_editor(project);
    assert!(!second.status.success());
    let answer = told(&second);
    assert!(
        answer.contains(&format!("already open in the headless editor with process id {pid}")),
        "{answer}"
    );
    let status = success(project, &["run", api::EDITOR_SESSION_STATUS]);
    assert_eq!(status["session"], started["session"]);
    let schema = success(project, &["list", create, "--schema"]);
    assert_eq!(schema["tools"][0]["inputSchema"]["type"], "object");
    let events = lines_of(project, &["stream", "operation.completed", "--once"]);
    assert!(!events.is_empty());
    let output = run(project, &["run", snapshot]);
    assert!(output.status.success(), "{}", told(&output));
    let job = job_in_editor(project, &output);
    assert!(job.job_id.as_str().starts_with(started["session"].as_str().unwrap()));
    let observed = lines_of(
        project,
        &["stream", "job.completed", "--job-id", job.job_id.as_str(), "--once"],
    );
    let observed = observed.last().unwrap();
    assert_eq!(observed["job"]["status"], "succeeded");
    assert!(observed["job"]["result"]["value"]["nodes"].is_array());
    let socket = session.socket.clone();
    drop(session);
    assert!(!Path::new(&socket).exists());
    assert_eq!(open_editor(project), None);
    let refused = run(project, &["run", snapshot]);
    assert!(!refused.status.success());
    assert!(
        told(&refused).contains(api::LAUNCHER_EDITOR_START),
        "{}",
        told(&refused)
    );
    let fresh = start_editor(project);
    let _fresh = Session {
        project,
        socket: fresh["socket"].as_str().unwrap().into(),
    };
    assert!(
        !success(project, &["run", snapshot])["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["name"] == "Kept in session")
    );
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
    let host_socket = project.join("host.sock").display().to_string();
    let project_path = project.display().to_string();
    let start = start_arguments(project, None);
    for headless in [
        vec!["run", api::LAUNCHER_EDITOR_START, "--args", &start],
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
        let answer = told(&refused);
        assert!(answer.contains(named), "{headless:?}: {answer}");
    }
    assert_eq!(open_editor(project), Some(record));

    drop(window);
    let started = start_editor(project);
    drop(Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    });
}

#[test]
fn commands_reach_a_windowed_editor_from_its_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let window = Window::open(project, |run| run["operation"].clone());

    let status = api::EDITOR_SESSION_STATUS;
    assert_eq!(success(project, &["run", status]), status);
    let received = window.received();
    assert!(received.iter().all(|run| run["operation"] == status), "{received:?}");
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
    let start = ["run", api::LAUNCHER_EDITOR_START, "--args", &arguments];

    let started = &success(&near, &start);
    let _session = Session {
        project: &far,
        socket: started["socket"].as_str().unwrap_or_else(|| panic!("{started}")).into(),
    };
    assert_eq!(open_editor(&near), None);

    let schema = success(&far, &["list", CREATE_NODE, "--schema"]);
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
    let answer = told(&second);
    let named = format!("already open in the headless editor with process id {}", started["pid"]);
    assert!(answer.contains(&named), "{answer}");
    assert_eq!(open_editor(&far).unwrap()["pid"], started["pid"]);
}

#[test]
fn killing_a_session_frees_its_project_whatever_its_record_says() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let started = start_editor(project);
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
    let listed = run(project, &["list"]);
    assert!(listed.status.success(), "{}", told(&listed));
    let stderr = String::from_utf8_lossy(&listed.stderr);
    assert!(stderr.contains("No editor has project"), "{stderr}");

    let again = start_editor(project);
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
fn an_editor_started_with_an_idle_timeout_stops_itself_and_leaves_its_results_readable() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let snapshot = api::EDITOR_SESSION_SNAPSHOT;
    let started = success(
        project,
        &[
            "run",
            api::LAUNCHER_EDITOR_START,
            "--args",
            &start_arguments(project, Some(5)),
        ],
    );
    let _session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };

    let output = run(project, &["run", snapshot]);
    assert!(output.status.success(), "{}", told(&output));
    let job = job_in_editor(project, &output);
    assert!(job.job_id.as_str().starts_with(started["session"].as_str().unwrap()));
    assert_eq!(open_editor(project).unwrap()["endpoint"]["session"], started["session"]);

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while open_editor(project).is_some() {
        assert!(std::time::Instant::now() < deadline, "the session never stopped itself");
        std::thread::sleep(Duration::from_millis(100));
    }

    let observed = lines_of(
        project,
        &["stream", "job.completed", "--job-id", job.job_id.as_str(), "--once"],
    );
    assert_eq!(observed.last().unwrap()["job"]["status"], "succeeded");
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
    let started = start_editor(project);
    let session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };
    let on_session = |arguments: &[&str]| run(project, arguments);
    let read = |arguments: &[&str]| -> Value { success(project, arguments) };
    let node_names = || -> Vec<String> {
        read(&["run", "Acacia.Editor.Session.Snapshot"])["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["name"].as_str().unwrap().to_owned())
            .collect()
    };

    let status = read(&["run", "Acacia.Editor.Session.Status"]);
    assert_eq!(status["projectOpen"], true, "{status}");
    assert_eq!(status["mode"], "headless", "{status}");

    let world_path = "assets/worlds/main.acacia";
    fs::create_dir(project.join("assets/worlds")).unwrap();
    let batch = json!([
        {"operation":"Acacia.Editor.Session.WorldDocument.New","args":{"path":world_path}},
        create_step("Ground")
    ])
    .to_string();
    let built = read(&["run", "--batch", &batch]);
    let world_id = built["results"][0]["value"]["id"]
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
    let answer = told(&refused);
    assert!(answer.contains("rolled back"), "{answer}");
    assert!(!node_names().contains(&"Rolled back".to_owned()));

    // The revision is sampled as the session thread comes around, so read until
    // it holds still rather than racing the end of the last edit.
    let revision = || -> u64 {
        let mut last = u64::MAX;
        loop {
            let current = read(&["run", "Acacia.Editor.Session.Status"])["worldRevision"]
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
    let answer = told(&stale);
    assert!(answer.contains("read it again first"), "{answer}");
    assert!(!node_names().contains(&"Stale".to_owned()));
    let fresh = on_session(&[
        "run",
        CREATE_NODE,
        "--args",
        &args("Fresh"),
        "--expect-revision",
        &current.to_string(),
    ]);
    assert!(fresh.status.success(), "{}", told(&fresh));
    let fresh_job = job_in_editor(project, &fresh).job_id.as_str().to_owned();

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
    let afterwards = lines_of(project, &["stream", "job.completed", "--job-id", &fresh_job, "--once"]);
    assert_eq!(
        afterwards.last().unwrap()["job"]["status"],
        "succeeded",
        "{afterwards:?}"
    );
}

/// A bake answers with a job and carries on elsewhere, so the command has to
/// wait for the bake itself, not for its acknowledgement. The bake route comes
/// with the navigation package's editor.
#[cfg(feature = "acacia-navigation3d")]
#[test]
fn a_run_waits_until_a_job_has_really_finished() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'agentic-fixture'\n[engine.packages]\nenabled = ['acacia-navigation3d']\n",
    )
    .unwrap();
    fs::create_dir(project.join("assets")).unwrap();
    let started = start_editor(project);
    let _session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };
    let quad = json!({
        "vertices":[-10.0,0.0,-10.0,10.0,0.0,-10.0,10.0,0.0,10.0,-10.0,0.0,10.0],
        "indices":[0,2,1,0,3,2]
    })
    .to_string();
    let baked = success(
        project,
        &["run", "Acacia.Editor.Session.Navigation.Bake", "--args", &quad],
    );
    assert!(baked["polygonCount"].as_u64().unwrap() >= 1, "{baked}");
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
fn a_run_here_prints_warnings_on_stderr_while_stdout_stays_json() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    fs::create_dir_all(project.join(".acacia/editor")).unwrap();
    fs::write(project.join(".acacia/editor/jobs"), b"blocker").unwrap();

    let single = run_default_log(project, &["run", api::PROJECT_ENGINE_PACKAGES_LIST]);
    let single_stdout = String::from_utf8(single.stdout).unwrap();
    let single_stderr = String::from_utf8(single.stderr).unwrap();
    assert!(
        single.status.success(),
        "stdout: {single_stdout}\nstderr: {single_stderr}"
    );
    serde_json::from_str::<Value>(&single_stdout).expect("single stdout parses as JSON");
    assert!(
        single_stderr.contains("Cannot keep job records in the project"),
        "expected warning on stderr: {single_stderr}"
    );
    assert!(
        !single_stderr.contains("\x1b["),
        "piped stderr should not emit ANSI: {single_stderr}"
    );
}

#[test]
fn a_batch_in_a_session_reads_the_warnings_the_session_logged() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    fs::create_dir_all(project.join(".acacia/editor")).unwrap();
    fs::write(project.join(".acacia/editor/jobs"), b"blocker").unwrap();
    let started = start_editor(project);
    let _session = Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    };

    let batch = json!([
        {"operation": api::EDITOR_SESSION_SNAPSHOT},
        {"operation": api::EDITOR_SESSION_CONSOLE_GET_ENTRIES}
    ])
    .to_string();
    let output = run_default_log(project, &["run", "--batch", &batch]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "stdout: {stdout}\nstderr: {stderr}");
    let batch: Value = serde_json::from_str(&stdout).expect("batch stdout parses as JSON");
    assert_eq!(batch["stoppedOnError"], false, "{batch}");
    let entries = batch["results"][1]["value"].as_array().expect("console entries array");
    assert!(
        entries.iter().any(|entry| {
            entry["level"] == "Warn"
                && entry["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("Cannot record a job"))
        }),
        "tracing warning missing from the session's console entries: {entries:?}"
    );
}

#[test]
fn persistent_session_log_is_named_after_host_pid_and_captures_warnings_and_console_entries() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);

    let start_output = run_default_log(
        project,
        &[
            "run",
            api::LAUNCHER_EDITOR_START,
            "--args",
            &start_arguments(project, None),
        ],
    );
    let start_stdout = String::from_utf8(start_output.stdout).unwrap();
    let start_stderr = String::from_utf8(start_output.stderr).unwrap();
    assert!(
        start_output.status.success(),
        "stdout: {start_stdout}\nstderr: {start_stderr}"
    );
    let started: Value = serde_json::from_str(&start_stdout).unwrap();
    let host_pid = started["pid"].as_u64().expect("the start reports the host pid");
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
    let snapshot = success(project, &["run", api::EDITOR_SESSION_SNAPSHOT]);
    assert!(snapshot["nodes"].is_array(), "{snapshot}");

    let console = success(project, &["run", api::EDITOR_SESSION_CONSOLE_GET_ENTRIES]);
    let entries = console.as_array().expect("console entries");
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

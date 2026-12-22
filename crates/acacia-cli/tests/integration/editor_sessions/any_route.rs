//! `acacia run <ROUTE>`, `acacia list` and `acacia stream`: any route, in the
//! process that serves its scope.

use super::{
    routing::{command, job_in_editor, recording_sessions, text},
    *,
};
use acacia_editor_protocol::{jobs::JobStatus, routes::api};
#[cfg(target_os = "linux")]
use acacia_launcher::{
    instance::{LauncherInstance, LauncherInstancePaths, StartLauncherOutcome},
    store::LauncherStore,
};

/// A route of each scope that takes no arguments and changes nothing.
pub(super) const LAUNCHER: &str = api::LAUNCHER_PROJECTS_LIST;
pub(super) const PROJECT: &str = api::PROJECT_ENGINE_PACKAGES_LIST;
pub(super) const SESSION: &str = api::EDITOR_SESSION_SNAPSHOT;
pub(super) const WINDOW: &str = api::EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS;

/// A project beside a launcher home of its own, so no route sees the projects
/// of whoever runs the tests.
pub(super) struct Fixture {
    folder: tempfile::TempDir,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("game")).unwrap();
        fs::create_dir(folder.path().join("home")).unwrap();
        let fixture = Self { folder };
        project_fixture(&fixture.project());
        fixture
    }

    pub(super) fn project(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join("game")
    }

    pub(super) fn home(&self) -> PathBuf {
        self.folder.path().join("home")
    }

    fn acacia(&self, arguments: &[&str]) -> Output {
        let mut command = command(&self.project());
        if arguments.contains(&LAUNCHER) {
            command.env("ACACIA_HOME", self.home());
        }
        run_command(&mut command, arguments)
    }

    /// The one line of JSON a command that succeeds has on standard output.
    fn answer(&self, arguments: &[&str]) -> Value {
        let output = self.acacia(arguments);
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        only_line(&output)
    }

    /// Why a command failed, which left standard output empty.
    fn refusal(&self, arguments: &[&str]) -> String {
        let output = self.acacia(arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {output:?}");
        assert_eq!(text(&output.stdout), "", "{arguments:?}");
        text(&output.stderr).to_owned()
    }

    /// Start the headless editor of the project the way a refusal says to.
    pub(super) fn start_editor(&self) -> HeadlessEditor<'_> {
        let arguments = json!({"project":self.project(),"headless":true}).to_string();
        let started = self.answer(&["run", api::LAUNCHER_EDITOR_START, "--args", &arguments]);
        assert_eq!(started["mode"], "headless", "{started}");
        HeadlessEditor { fixture: self }
    }
}

/// A headless editor, closed when the test is done with it.
pub(super) struct HeadlessEditor<'a> {
    fixture: &'a Fixture,
}

impl HeadlessEditor<'_> {
    pub(super) fn close(self) {
        let answer = self.fixture.answer(&["run", api::EDITOR_SESSION_CLOSE]);
        assert_eq!(answer, json!({"closing":true}));
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while open_editor(&self.fixture.project()).is_some() {
            assert!(std::time::Instant::now() < deadline, "the editor never closed");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for HeadlessEditor<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.fixture.acacia(&["run", api::EDITOR_SESSION_CLOSE]);
        }
    }
}

fn only_line(output: &Output) -> Value {
    let told = text(&output.stdout);
    assert_eq!(told.lines().count(), 1, "{told}");
    serde_json::from_str(told).unwrap()
}

#[test]
fn with_no_editor_open_a_project_route_runs_here_and_a_session_route_nowhere() {
    let fixture = Fixture::new();
    assert!(fixture.answer(&["run", LAUNCHER]).is_array());
    assert_eq!(recording_sessions(&fixture.project()), 0);

    let output = fixture.acacia(&["run", PROJECT]);
    assert!(output.status.success(), "{output:?}");
    assert!(!only_line(&output).is_null());
    assert!(!text(&output.stderr).contains("The open editor"), "{output:?}");
    assert_eq!(recording_sessions(&fixture.project()), 1);

    for operation in [SESSION, WINDOW] {
        let refusal = fixture.refusal(&["run", operation]);
        assert!(
            refusal.contains(operation) && refusal.contains(api::LAUNCHER_EDITOR_START),
            "{refusal}"
        );
    }
    assert_eq!(recording_sessions(&fixture.project()), 1);
}

#[test]
fn a_headless_editor_runs_project_and_session_routes() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let here = fixture.answer(&["run", PROJECT]);
    let editor = fixture.start_editor();
    let sessions = recording_sessions(&project);

    let output = fixture.acacia(&["run", PROJECT]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(only_line(&output), here);
    let job = job_in_editor(&project, &output);
    assert_eq!((job.label.as_str(), job.status), (PROJECT, JobStatus::Succeeded));

    let batch = json!([{"operation":PROJECT},{"operation":SESSION}]).to_string();
    let both = fixture.answer(&["run", "--batch", &batch]);
    assert_eq!(both["results"][0]["value"], here);
    assert!(both["results"][1]["value"]["nodes"].is_array(), "{both}");
    assert_eq!(both["stoppedOnError"], false);

    let refusal = fixture.refusal(&["run", WINDOW]);
    assert!(refusal.contains("a headless editor does not serve"), "{refusal}");
    assert!(fixture.answer(&["run", LAUNCHER]).is_array());
    assert_eq!(
        recording_sessions(&project),
        sessions + 1,
        "more than the editor left a record"
    );

    editor.close();
    assert_eq!(fixture.answer(&["run", PROJECT]), here);
    assert_eq!(recording_sessions(&project), sessions + 2);
}

#[test]
fn a_windowed_editor_runs_all_but_launcher_routes() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let window = Window::open(&project, |run| run["operation"].clone());
    for operation in [PROJECT, SESSION, WINDOW] {
        assert_eq!(fixture.answer(&["run", operation]), operation);
        assert_eq!(window.received().last().unwrap()["operation"], operation);
    }
    let asked = window.received().len();
    assert!(fixture.answer(&["run", LAUNCHER]).is_array());
    assert_eq!(window.received().len(), asked);
    assert_eq!(recording_sessions(&project), 0);
}

/// On Linux the runtime directory, and so the launcher these tests ask, is the
/// one the environment names.
#[cfg(target_os = "linux")]
#[test]
fn the_launcher_app_that_is_open_is_asked_to_focus() {
    let fixture = Fixture::new();
    let window = Window::open(&fixture.project(), |_| Value::Null);
    let runtime = tempfile::tempdir().unwrap();
    let focus = || {
        let mut command = command(&fixture.project());
        command.env("XDG_RUNTIME_DIR", runtime.path());
        run_command(&mut command, &["run", api::LAUNCHER_FOCUS])
    };
    let nobody = focus();
    assert_eq!(nobody.status.code(), Some(1), "{nobody:?}");
    assert!(text(&nobody.stderr).contains("none is open"), "{nobody:?}");

    let store = LauncherStore::at(fixture.home());
    let paths = LauncherInstancePaths::in_dirs(store.paths(), &runtime.path().join("acacia"));
    let StartLauncherOutcome::Primary(app) = LauncherInstance::start(&paths, &store, None).unwrap() else {
        panic!("another launcher holds the lock of this test");
    };
    let answered = focus();
    assert!(answered.status.success(), "{answered:?}");
    assert!(app.take_requests().focus);
    assert_eq!(window.received(), [] as [Value; 0], "the editor was asked too");
}

#[test]
fn a_run_that_no_one_place_can_do_starts_nowhere() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let batch = |operations: &[&str]| {
        let calls: Vec<_> = operations
            .iter()
            .map(|operation| json!({"operation":operation}))
            .collect();
        json!(calls).to_string()
    };
    let launcher_and = |operation| batch(&[LAUNCHER, operation]);
    let refused = |arguments: &[&str], names: &[&str]| {
        let refusal = fixture.refusal(arguments);
        assert!(names.iter().all(|name| refusal.contains(name)), "{refusal}");
    };
    let refused_anywhere = || {
        refused(
            &["run", "--batch", &launcher_and(SESSION)],
            &[LAUNCHER, SESSION, "send them apart"],
        );
        for operation in [PROJECT, LAUNCHER] {
            refused(&["run", operation, "--atomic"], &[operation, "atomic"]);
            refused(
                &["run", operation, "--expect-revision", "1"],
                &[operation, "expectRevision"],
            );
        }
    };

    refused_anywhere();
    assert_eq!(recording_sessions(&project), 0);
    let together = launcher_and(PROJECT);
    let answered = fixture.answer(&["run", "--batch", &together]);
    assert_eq!(answered["results"].as_array().unwrap().len(), 2);
    assert_eq!(recording_sessions(&project), 1);

    let window = Window::open(&project, |_| Value::Null);
    refused_anywhere();
    refused(&["run", "--batch", &together], &[LAUNCHER, PROJECT, "send them apart"]);
    assert_eq!(window.received(), [] as [Value; 0]);
    assert_eq!(recording_sessions(&project), 1);
}

#[test]
fn list_adds_the_routes_of_the_open_editor() {
    let fixture = Fixture::new();
    let names = |output: &Output| {
        let page = only_line(output);
        assert_eq!(page["nextOffset"], Value::Null, "{page}");
        let tools = page["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let everything = ["list", "--limit", "500"];
    let output = fixture.acacia(&everything);
    let without = names(&output);
    assert!(text(&output.stderr).contains(api::LAUNCHER_EDITOR_START), "{output:?}");
    assert!(
        [LAUNCHER, PROJECT]
            .iter()
            .all(|name| without.iter().any(|listed| listed == name))
    );
    assert!(!without.iter().any(|listed| listed == SESSION));
    let refusal = fixture.refusal(&["list", SESSION, "--schema"]);
    assert!(refusal.contains(api::LAUNCHER_EDITOR_START), "{refusal}");

    let editor = fixture.start_editor();
    let output = fixture.acacia(&everything);
    let with = names(&output);
    assert_eq!(text(&output.stderr), "");
    assert!(without.iter().all(|name| with.contains(name)));
    assert!(with.iter().any(|listed| listed == SESSION));
    assert!(!with.iter().any(|listed| listed == WINDOW));
    let schema = fixture.answer(&["list", SESSION, "--schema"]);
    assert_eq!(schema["tools"][0]["name"], SESSION);
    assert_eq!(schema["tools"][0]["inputSchema"]["type"], "object");
    editor.close();
}

#[test]
fn stream_tells_the_events_of_the_open_editor_and_the_end_of_any_job() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let refusal = fixture.refusal(&["stream", "--once"]);
    assert!(refusal.contains(api::LAUNCHER_EDITOR_START), "{refusal}");

    let editor = fixture.start_editor();
    let output = fixture.acacia(&["run", PROJECT]);
    let job = job_in_editor(&project, &output);
    let id = job.job_id.as_str();
    let lines = |arguments: &[&str]| {
        let output = fixture.acacia(arguments);
        assert!(output.status.success(), "{output:?}");
        text(&output.stdout)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let told = lines(&["stream", "job.completed", "--job-id", id]);
    let [completed, ended] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!(completed["topic"], "job.completed");
    assert_eq!(completed["data"], json!({"jobId":id,"status":"succeeded"}));
    assert_eq!(ended["job"]["jobId"], id);
    assert_eq!(ended["job"]["status"], "succeeded");
    let cursor = completed["cursor"].as_str().unwrap();
    let after = lines(&["stream", "job.completed", "--cursor", cursor, "--once"]);
    assert_eq!(after, [] as [Value; 0]);
    editor.close();

    let told = lines(&["stream", "--job-id", id]);
    assert_eq!(told, std::slice::from_ref(ended), "a job ends the same in its record");
}

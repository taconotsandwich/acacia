use std::path::{Path, PathBuf};
use std::task::Waker;
use std::time::{Duration, Instant};

use acacia_editor::launcher::{RecentProjectEntry, SessionLauncher};
use acacia_editor::session::{EditorJobSnapshot, EditorJobStatus};
use acacia_editor_protocol::routes::{LauncherRoute, api};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, agentic};
use serde_json::{Value, json};

use super::*;
use crate::editor_services::EditorServices;
use crate::session_thread::SessionThread;

const WAIT: Duration = Duration::from_secs(10);

/// The result of a start, as the launcher answers it.
fn ready_editor() -> Value {
    json!({
        "project": "/work/forest",
        "pid": 7,
        "mode": "headless",
        "session": "forest",
        "socket": "/run/forest.sock",
    })
}

fn started() -> StartedEditor {
    StartedEditor {
        message: "/work/forest is open".into(),
        result: EditorHostValue::from_json(ready_editor()),
    }
}

fn failure() -> EditorHostError {
    EditorHostError {
        kind: EditorHostErrorKind::ExternalTool,
        message: "The editor exited.".into(),
    }
}

/// A start that `follow` follows.
fn start_that(
    follow: impl FnOnce(&AtomicBool, &dyn Fn(f32, &str)) -> Result<StartedEditor, EditorHostError> + Send + 'static,
) -> Box<dyn EditorStart> {
    Box::new(follow)
}

/// The job of `id` as `starts` leaves it once `done` holds of it.
fn job_once(
    starts: &mut EditorStarts,
    session: &mut EditorSession,
    id: EditorJobId,
    done: impl Fn(&EditorJobSnapshot) -> bool,
) -> EditorJobSnapshot {
    let deadline = Instant::now() + WAIT;
    loop {
        starts.tick(session);
        let job = session.job(id).expect("the session holds the job of the start");
        if done(&job) {
            return job;
        }
        assert!(Instant::now() < deadline, "{job:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ended(job: &EditorJobSnapshot) -> bool {
    !matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running)
}

/// Wait for a flag another thread sets, such as the one that stops a start.
fn wait_for(flag: &AtomicBool) {
    let deadline = Instant::now() + WAIT;
    while !flag.load(Ordering::Relaxed) {
        assert!(Instant::now() < deadline, "the flag was not set");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_start_shows_its_steps_and_ends_with_what_the_editor_answered() {
    let mut starts = EditorStarts::default();
    let mut session = EditorSession::new();
    let (go, wait) = mpsc::channel::<()>();
    let id = starts.follow(
        &mut session,
        start_that(move |_stop, report| {
            report(0.29, "Import assets");
            wait.recv().unwrap();
            Ok(started())
        }),
    );

    let running = job_once(&mut starts, &mut session, id, |job| job.progress_percent > 0);
    assert_eq!(running.status, EditorJobStatus::Running);
    assert_eq!(
        (running.progress_percent, running.message.as_str()),
        (29, "Import assets")
    );
    assert!(!starts.tick(&mut session), "nothing moved since");

    go.send(()).unwrap();
    let job = job_once(&mut starts, &mut session, id, ended);
    assert_eq!(job.status, EditorJobStatus::Succeeded);
    assert_eq!(job.message, "/work/forest is open");
    assert_eq!(job.result, Some(ready_editor()));
    assert!(!starts.cancel(id), "an ended start is not followed");
}

#[test]
fn starts_are_followed_side_by_side() {
    let mut starts = EditorStarts::default();
    let mut session = EditorSession::new();
    let (go, wait) = mpsc::channel::<()>();
    let slow = starts.follow(
        &mut session,
        start_that(move |_stop, _report| {
            wait.recv().unwrap();
            Ok(started())
        }),
    );
    let failing = starts.follow(&mut session, start_that(|_stop, _report| Err(failure())));

    let job = job_once(&mut starts, &mut session, failing, ended);
    assert_eq!(job.status, EditorJobStatus::Failed);
    assert_eq!(job.message, "The editor exited.");
    assert_eq!(job.error_kind, Some(EditorCommandErrorKind::ExternalTool));
    assert_eq!(session.job(slow).unwrap().status, EditorJobStatus::Running);

    go.send(()).unwrap();
    let job = job_once(&mut starts, &mut session, slow, ended);
    assert_eq!(job.status, EditorJobStatus::Succeeded);
}

#[test]
fn a_cancelled_start_ends_once_its_editor_has_stopped() {
    let mut starts = EditorStarts::default();
    let mut session = EditorSession::new();
    let (go, wait) = mpsc::channel::<()>();
    let id = starts.follow(
        &mut session,
        start_that(move |stop, _report| {
            wait_for(stop);
            wait.recv().unwrap();
            Err(failure())
        }),
    );

    assert!(starts.cancel(id));
    starts.tick(&mut session);
    assert_eq!(session.job(id).unwrap().status, EditorJobStatus::Running);

    go.send(()).unwrap();
    let job = job_once(&mut starts, &mut session, id, ended);
    assert_eq!(job.status, EditorJobStatus::Cancelled);
}

#[test]
fn an_editor_that_was_ready_before_its_cancel_is_started() {
    let mut starts = EditorStarts::default();
    let mut session = EditorSession::new();
    let id = starts.follow(
        &mut session,
        start_that(|stop, _report| {
            wait_for(stop);
            Ok(started())
        }),
    );

    assert!(starts.cancel(id));

    let job = job_once(&mut starts, &mut session, id, ended);
    assert_eq!(job.status, EditorJobStatus::Succeeded);
}

#[test]
fn a_start_that_ends_without_an_answer_fails_its_job() {
    let mut starts = EditorStarts::default();
    let mut session = EditorSession::new();
    let id = starts.follow(
        &mut session,
        start_that(|_stop, _report| panic!("the thread that follows the start ends here")),
    );

    let job = job_once(&mut starts, &mut session, id, ended);
    assert_eq!(job.status, EditorJobStatus::Failed);
    assert!(job.message.contains("not followed"), "{}", job.message);
}

/// How far the start of a [`GatedLauncher`] is.
#[derive(Clone, Debug, Default)]
struct Gates {
    starting: Arc<AtomicBool>,
    /// Set by the test to let the editor get ready.
    ready: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

/// A launcher whose editor is ready once the test says so, unless its start is
/// cancelled first. It refuses a project without a path.
#[derive(Debug)]
struct GatedLauncher(Gates);

impl SessionLauncher for GatedLauncher {
    fn dispatch(&self, _route: LauncherRoute, request: &EditorHostRequest) -> EditorHostResponse {
        panic!("{} is a job", request.api);
    }

    fn start_editor(&self, request: &EditorHostRequest) -> Result<Box<dyn EditorStart>, EditorHostError> {
        if request.arguments["project"].as_str() == Some("") {
            return Err(failure());
        }
        let gates = self.0.clone();
        Ok(start_that(move |stop, _report| {
            gates.starting.store(true, Ordering::Relaxed);
            let deadline = Instant::now() + WAIT;
            while !gates.ready.load(Ordering::Relaxed) {
                if stop.load(Ordering::Relaxed) {
                    gates.stopped.store(true, Ordering::Relaxed);
                    return Err(failure());
                }
                assert!(Instant::now() < deadline, "the start neither went on nor was stopped");
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(started())
        }))
    }

    fn recents_file(&self) -> PathBuf {
        PathBuf::new()
    }

    fn recent_projects(&self) -> Vec<RecentProjectEntry> {
        Vec::new()
    }

    fn record_opened_project(&self, _project: &Path) -> Result<EditorHostValue, EditorHostError> {
        Ok(EditorHostValue::Null)
    }

    fn prune_recent_projects(&self) -> Result<(), EditorHostError> {
        Ok(())
    }

    fn clear_recent_projects(&self) -> Result<(), EditorHostError> {
        Ok(())
    }
}

/// A running editor whose launcher is a [`GatedLauncher`].
struct Editor {
    owner: SessionThread,
    gates: Gates,
}

impl Editor {
    fn open() -> Self {
        crate::initialize_editor_registry();
        let gates = Gates::default();
        let launcher = GatedLauncher(gates.clone());
        let owner = SessionThread::spawn_services(|| {
            EditorServices::headless(EditorSession::new().with_launcher(launcher)).map_err(Into::into)
        })
        .unwrap();
        owner
            .handle()
            .run_frames(Duration::from_millis(5), Waker::noop().clone());
        Self { owner, gates }
    }

    /// Call `api` as code in the editor's process does.
    fn call(&self, api: &str, arguments: Value) -> EditorHostResponse {
        self.owner.handle().dispatch(agentic::request(api, arguments).unwrap())
    }

    fn answer(&self, api: &str, arguments: Value) -> Value {
        let response = self.call(api, arguments);
        assert_eq!(response.error, None, "{api}");
        serde_json::to_value(response.value).unwrap()
    }

    /// Submit a run of one call and answer its id.
    fn run(&self, operation: &str, args: Value) -> Value {
        self.answer("run", json!({"operation": operation, "args": args}))["jobId"].clone()
    }

    fn job(&self, id: &Value) -> Value {
        self.answer("observe", json!({"jobId": id}))["job"].clone()
    }

    fn finished(&self, id: &Value) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let job = self.job(id);
            if !matches!(job["status"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_run_of_the_start_route_ends_with_the_editor_that_is_ready() {
    let editor = Editor::open();
    let forest = json!({"project": "/work/forest"});

    let run = editor.run(api::LAUNCHER_EDITOR_START, forest.clone());
    wait_for(&editor.gates.starting);
    assert_eq!(editor.job(&run)["status"], "running");
    let started = editor.answer(api::LAUNCHER_EDITOR_START, forest);
    assert_eq!(started["message"], "The editor is starting.");
    assert_eq!(editor.job(&started["jobId"])["status"], "running");

    editor.gates.ready.store(true, Ordering::Relaxed);
    for id in [&run, &started["jobId"]] {
        let job = editor.finished(id);
        assert_eq!(job["status"], "succeeded", "{job}");
        assert_eq!(job["result"]["value"], ready_editor(), "{job}");
    }
    editor.owner.stop().unwrap();
}

#[test]
fn cancelling_a_run_of_the_start_route_stops_the_starting_editor() {
    let editor = Editor::open();
    let run = editor.run(api::LAUNCHER_EDITOR_START, json!({"project": "/work/forest"}));
    wait_for(&editor.gates.starting);

    editor.run(api::EDITOR_SESSION_JOBS_CANCEL, json!({"jobId": run}));

    wait_for(&editor.gates.stopped);
    let job = editor.finished(&run);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["result"]["error"]["code"], "cancelled", "{job}");
    editor.owner.stop().unwrap();
}

#[test]
fn a_refused_start_is_no_job() {
    let editor = Editor::open();
    let nowhere = json!({"project": ""});

    let refused = editor.call(api::LAUNCHER_EDITOR_START, nowhere.clone());
    assert_eq!(refused.error, Some(failure()));
    let job = editor.finished(&editor.run(api::LAUNCHER_EDITOR_START, nowhere));

    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["result"]["error"]["message"], failure().message, "{job}");
    let jobs = editor.owner.handle().with_session(|session| session.snapshot().jobs);
    assert!(jobs.unwrap().is_empty());
    editor.owner.stop().unwrap();
}

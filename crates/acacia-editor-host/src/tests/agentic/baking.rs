use super::*;
use crate::lighting_bakes::{LightingBakeError, LightingBakeJobs, LightingBakeProvider};
use crate::render_coordinator::RenderCoordinator;
use crate::session_thread::SessionThread;
use acacia_editor::host::{NavBakeRequest, package_routes::LiveRouteServices};
use acacia_editor::play::{NavBakeParams, NavBakeReport};
use acacia_editor::session::{EditorJobId, EditorJobKind, EditorJobSnapshot, EditorJobStatus, EditorRefreshHint};
use acacia_editor_protocol::routes::LightingBakeAction;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::Waker,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(30);

/// A running session whose bakes last until the test answers them.
struct Bakes {
    owner: SessionThread,
    entered: mpsc::Receiver<()>,
    release: mpsc::Sender<Result<NavBakeReport, String>>,
}

impl Bakes {
    fn start() -> Self {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel::<Result<NavBakeReport, String>>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let owner = SessionThread::spawn_services(move || {
            let services = fixture();
            services.background().set_nav_mesh_baker(Arc::new(move |_bake| {
                let _ = entered_tx.send(());
                release_rx
                    .lock()
                    .unwrap()
                    .recv()
                    .unwrap_or_else(|_| Err("The test ended.".into()))
            }));
            Rc::try_unwrap(services).map_err(|_| "Fixture retained the services".into())
        })
        .unwrap();
        owner
            .handle()
            .run_frames(Duration::from_millis(5), Waker::noop().clone());
        Self {
            owner,
            entered,
            release,
        }
    }

    fn dispatch(&self, api: &str, arguments: Value) -> Value {
        let response = self
            .owner
            .handle()
            .dispatch(acacia_editor_protocol::agentic::request(api, arguments).unwrap());
        assert!(response.is_success(), "{response:?}");
        serde_json::to_value(response.value).unwrap()
    }

    /// Start a bake the way the navigation package's route does.
    fn bake(&self) -> EditorJobId {
        self.owner
            .handle()
            .with_services(|services| {
                services.start_nav_mesh_bake(NavBakeRequest {
                    vertices: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
                    indices: vec![0, 2, 1],
                    params: NavBakeParams::default(),
                })
            })
            .flatten()
            .expect("background work is running")
    }

    fn cancel(&self, id: EditorJobId) {
        self.owner.handle().with_services(move |services| {
            let mut session = services.session().borrow_mut();
            services.background().cancel_job(&mut session, id);
        });
    }

    fn job(&self, id: EditorJobId) -> EditorJobSnapshot {
        self.owner
            .handle()
            .with_session(move |session| session.job(id))
            .flatten()
            .expect("the session holds the bake's job")
    }

    fn finished(&self, id: EditorJobId) -> EditorJobSnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            let job = self.job(id);
            if !matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn report() -> NavBakeReport {
    NavBakeReport {
        polygon_count: 3,
        vertex_count: 5,
        bounds_min: [0.0; 3],
        bounds_max: [1.0; 3],
    }
}

#[test]
fn a_bake_leaves_the_session_free_and_reports_through_its_job() {
    let bakes = Bakes::start();
    let id = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(bakes.job(id).status, EditorJobStatus::Running);
    // The session answers something else while the bake holds.
    bakes.dispatch("list", json!({"query":"fixture"}));

    bakes.release.send(Ok(report())).unwrap();
    let job = bakes.finished(id);
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{job:?}");
    let result = job.result.as_ref().expect("a finished bake reports");
    assert_eq!(result["polygonCount"], 3, "{job:?}");
    assert_eq!(job.message, "Baked a navmesh of 3 polygons and 5 vertices.");
    bakes.owner.stop().unwrap();
}

#[test]
fn a_failed_bake_fails_its_job_with_the_reason() {
    let bakes = Bakes::start();
    let id = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    bakes.release.send(Err("Malformed geometry.".into())).unwrap();
    let job = bakes.finished(id);
    assert_eq!(job.status, EditorJobStatus::Failed, "{job:?}");
    assert_eq!(job.message, "Malformed geometry.");
    bakes.owner.stop().unwrap();
}

#[test]
fn bakes_run_one_at_a_time_and_cancel_running_or_waiting() {
    let bakes = Bakes::start();
    let first = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    let waiting = bakes.bake();
    let last = bakes.bake();
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        bakes.entered.try_recv().is_err(),
        "a second bake started beside the first"
    );

    bakes.cancel(waiting);
    assert_eq!(bakes.finished(waiting).status, EditorJobStatus::Cancelled);

    // The running bake's answer stops mattering at once, and the next one starts.
    bakes.cancel(first);
    assert_eq!(bakes.finished(first).status, EditorJobStatus::Cancelled);
    bakes.release.send(Ok(report())).unwrap();
    bakes.entered.recv_timeout(WAIT).unwrap();
    bakes.release.send(Ok(report())).unwrap();
    assert_eq!(bakes.finished(last).status, EditorJobStatus::Succeeded);
    bakes.owner.stop().unwrap();
}

/// Whether the lighting bake [`Lighting`] stands for was cancelled.
static LIGHTING_CANCELLED: AtomicBool = AtomicBool::new(false);

/// A lighting bake that runs as a session job and ends only when the test says.
#[derive(Default)]
struct Lighting {
    running: Option<EditorJobId>,
}

impl LightingBakeJobs for Lighting {
    fn start(
        &mut self,
        session: &mut acacia_editor::session::EditorSession,
        _render: &RenderCoordinator,
        _action: LightingBakeAction,
    ) -> Result<EditorJobId, LightingBakeError> {
        let id = session.enqueue_job(EditorJobKind::Custom("LightingBake".into()), "Bake Scene Lighting");
        session.start_job(id);
        self.running = Some(id);
        Ok(id)
    }

    fn cancel(&mut self, session: &mut acacia_editor::session::EditorSession, id: EditorJobId) -> bool {
        if self.running != Some(id) {
            return false;
        }
        LIGHTING_CANCELLED.store(true, Ordering::SeqCst);
        session.cancel_job(id);
        self.running = None;
        true
    }

    fn tick(
        &mut self,
        _session: &mut acacia_editor::session::EditorSession,
        _render: &RenderCoordinator,
    ) -> Vec<EditorRefreshHint> {
        Vec::new()
    }

    fn scan_profile(
        &mut self,
        _session: &mut acacia_editor::session::EditorSession,
        _render: &RenderCoordinator,
    ) -> Vec<EditorRefreshHint> {
        Vec::new()
    }

    fn shutdown(&mut self) {}
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(LightingBakeProvider {
        package: "acacia-lighting-fixture",
        create: || Box::<Lighting>::default(),
    });
}

impl Bakes {
    /// Start a scene lighting bake as a run, and answer with the run's id.
    fn run_lighting_bake(&self) -> Value {
        let run = self.dispatch("run", json!({"operation":routes::api::PROJECT_LIGHTING_BAKE}));
        run["jobId"].clone()
    }

    fn run(&self, id: &Value) -> Value {
        self.dispatch("observe", json!({"jobId":id}))["job"].clone()
    }

    /// The lighting bake's session job once the bake has started.
    fn lighting_job(&self) -> EditorJobSnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            let found = self
                .owner
                .handle()
                .with_session(|session| {
                    session
                        .jobs()
                        .into_iter()
                        .find(|job| job.kind == EditorJobKind::Custom("LightingBake".into()))
                })
                .flatten();
            if let Some(job) = found {
                return job;
            }
            assert!(Instant::now() < deadline, "the lighting bake never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn progress(&self, id: EditorJobId, percent: u8, message: &'static str) {
        self.owner
            .handle()
            .with_session(move |session| session.update_job_progress(id, percent, message))
            .unwrap();
    }

    fn settled(&self, run: &Value) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let job = self.run(run);
            if !matches!(job["status"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn events(&self, topic: &str) -> Vec<Value> {
        self.dispatch("observe", json!({"topic":topic}))["events"]
            .as_array()
            .unwrap()
            .clone()
    }
}

#[test]
fn a_lighting_bake_run_ends_with_the_bake_and_reports_its_phases_as_job_events() {
    let bakes = Bakes::start();
    let run = bakes.run_lighting_bake();
    let job = bakes.lighting_job();
    bakes.progress(job.id, 30, "Tracing: 3/10");
    bakes.progress(job.id, 90, "Publishing: 9/10");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(bakes.run(&run)["status"], "running");

    bakes
        .owner
        .handle()
        .with_session(move |session| session.complete_job(job.id, "Published 1 baked lighting sources."))
        .unwrap();
    let ended = bakes.settled(&run);
    assert_eq!(ended["status"], "succeeded", "{ended}");
    assert_eq!(
        ended["result"]["value"]["message"], "Published 1 baked lighting sources.",
        "{ended}"
    );
    let phases: Vec<_> = bakes
        .events("job.progress")
        .into_iter()
        .filter(|event| event["data"]["jobId"] == run)
        .map(|event| event["data"]["message"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        phases.iter().any(|message| message == "Tracing: 3/10")
            && phases.iter().any(|message| message == "Publishing: 9/10"),
        "{phases:?}"
    );
    assert!(
        phases
            .iter()
            .all(|message| message != "Published 1 baked lighting sources."),
        "the end of the bake is no progress: {phases:?}"
    );
    bakes.owner.stop().unwrap();
}

#[test]
fn code_that_starts_a_lighting_bake_gets_the_run_job_to_observe() {
    let bakes = Bakes::start();
    let started = bakes.dispatch(routes::api::PROJECT_LIGHTING_BAKE, json!({}));
    let job = bakes.lighting_job();
    let run = &started["jobId"];
    assert_eq!(started, json!({"jobId":run,"message":"Baking scene lighting."}));
    assert_eq!(bakes.run(run)["status"], "running");

    let finish = move |session: &mut acacia_editor::session::EditorSession| session.complete_job(job.id, "Published.");
    bakes.owner.handle().with_session(finish).unwrap();
    assert_eq!(bakes.settled(run)["result"]["value"], json!({"message":"Published."}));
    bakes.owner.stop().unwrap();
}

#[test]
fn cancelling_a_lighting_bake_run_cancels_the_bake() {
    let bakes = Bakes::start();
    let run = bakes.run_lighting_bake();
    let job = bakes.lighting_job();
    LIGHTING_CANCELLED.store(false, Ordering::SeqCst);
    bakes.dispatch(
        "run",
        json!({"operation":routes::api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":run}}),
    );
    let ended = bakes.settled(&run);
    assert_eq!(ended["status"], "cancelled", "{ended}");
    assert!(LIGHTING_CANCELLED.load(Ordering::SeqCst));
    assert_eq!(bakes.finished(job.id).status, EditorJobStatus::Cancelled);
    bakes.owner.stop().unwrap();
}

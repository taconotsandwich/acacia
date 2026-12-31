use super::*;
use crate::{
    builds::{RouteRunner, ScriptBuilder},
    session_thread::SessionThread,
    test_support::route_runner::{failed, fixture_runner},
};
use acacia_editor::project::{
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError, RouteWorker, RouteWorkerError,
};
use acacia_editor_protocol::build::{BuildProfileId, BuildReport, BuildResultKind};
use std::{
    sync::{Arc, Mutex, mpsc},
    task::Waker,
    time::{Duration, Instant},
};

pub(super) const WAIT: Duration = Duration::from_secs(30);

/// What a [`GatedRoute`] reports once it runs.
pub(super) const GATED: &str = "The build waits at the gate.";

/// A Project route in a worker that lasts until the test ends it, the job is
/// cancelled or its [`Gate`] is gone.
struct GatedRoute {
    entered: mpsc::Sender<RouteWorker>,
    release: Mutex<mpsc::Receiver<Result<(), i32>>>,
    cancelled: mpsc::Sender<()>,
}

impl GatedRoute {
    fn run(
        &self,
        worker: &RouteWorker,
        cancel: &BuildCancelHandle,
        report: &mut dyn FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        report(GATED.into());
        self.entered.send(worker.clone()).unwrap();
        let release = self.release.lock().unwrap();
        loop {
            if cancel.is_cancelled() {
                let _ = self.cancelled.send(());
                return Err(RouteWorkerError::Cancelled);
            }
            match release.recv_timeout(Duration::from_millis(2)) {
                Ok(Ok(())) => return Ok(json!({"made":worker.api})),
                Ok(Err(code)) => return Err(failed(format!("The worker exited with code {code}."))),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(RouteWorkerError::Cancelled),
            }
        }
    }
}

/// A running session whose workers go through a [`GatedRoute`].
pub(super) struct Gate {
    /// Dropped before `owner`, whose thread may be waiting for the build.
    pub(super) release: mpsc::Sender<Result<(), i32>>,
    pub(super) owner: SessionThread,
    pub(super) entered: mpsc::Receiver<RouteWorker>,
    pub(super) cancelled: mpsc::Receiver<()>,
    pub(super) project: tempfile::TempDir,
}

impl Gate {
    pub(super) fn start() -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("follow.acaprj"),
            "[project]\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]\n",
        )
        .unwrap();
        let root = project.path().display().to_string();
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let (cancelled_tx, cancelled) = mpsc::channel();
        let route = GatedRoute {
            entered: entered_tx,
            release: Mutex::new(release_rx),
            cancelled: cancelled_tx,
        };
        let owner = SessionThread::spawn_services(move || {
            let mut state = EditorState::default();
            state.set_project("Follow", root, "Loaded");
            state.new_world("assets/worlds/main.acacia");
            let services = fixture_with(state);
            services
                .background()
                .set_route_runner(fixture_runner(move |worker, _, cancel, report| {
                    route.run(worker, cancel, report)
                }));
            Rc::try_unwrap(services).map_err(|_| "Fixture retained the services".into())
        })
        .unwrap();
        owner
            .handle()
            .run_frames(Duration::from_millis(5), Waker::noop().clone());
        Self {
            release,
            owner,
            entered,
            cancelled,
            project,
        }
    }

    pub(super) fn dispatch(&self, api: &str, arguments: Value) -> Value {
        let response = self
            .owner
            .handle()
            .dispatch(acacia_editor_protocol::agentic::request(api, arguments).unwrap());
        assert!(response.is_success(), "{response:?}");
        serde_json::to_value(response.value).unwrap()
    }

    /// Submit a run of one call and answer its id.
    pub(super) fn run(&self, operation: &str, args: Value) -> Value {
        self.dispatch("run", json!({"operation":operation,"args":args}))["jobId"].clone()
    }

    pub(super) fn run_build_then_create(&self) -> Value {
        let submitted = self.dispatch(
            "run",
            json!({"batch":[
                {"operation":routes::api::PROJECT_BUILD,"args":{"target":"web"}},
                {"operation":"Fixture.Editor.Session.Create","args":{"name":"After build"}}
            ]}),
        );
        self.entered.recv_timeout(WAIT).unwrap();
        submitted["jobId"].clone()
    }

    pub(super) fn job(&self, id: &Value) -> Value {
        self.dispatch("observe", json!({"jobId":id}))["job"].clone()
    }

    pub(super) fn finished(&self, id: &Value) -> Value {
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

    fn created_after_build(&self) -> bool {
        self.owner
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .any(|node| node.name == "After build")
    }
}

#[test]
fn a_job_step_lasts_as_long_as_its_job_and_reports_how_it_ended() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    // Plenty of frames for a run that took the job's start as the end of its step.
    std::thread::sleep(Duration::from_millis(100));
    let job = gate.job(&id);
    assert_eq!(job["status"], "running", "{job}");
    assert!(!gate.created_after_build());

    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    let report = &job["result"]["results"][0]["value"];
    assert_eq!(report["profile"], "web-dev", "{job}");
    assert_eq!(report["result"], "Succeeded", "{job}");
    assert!(gate.created_after_build());
    gate.owner.stop().unwrap();
}

/// The two forms of the build route's arguments, and the profile each builds.
/// The second waits for its build unless told otherwise.
const BUILDS: [(&str, &str); 2] = [
    (r#"{"target":"web","outputPath":"artifacts/player"}"#, "web-dev"),
    (r#"{"id":"linux-dev"}"#, "linux-dev"),
];

#[test]
fn a_run_of_the_build_route_waits_and_ends_with_the_build_result() {
    for (args, profile) in BUILDS {
        let gate = Gate::start();
        let id = gate.run(routes::api::PROJECT_BUILD, serde_json::from_str(args).unwrap());
        gate.entered.recv_timeout(WAIT).unwrap();
        assert_eq!(gate.job(&id)["status"], "running", "{args}");
        gate.release.send(Ok(())).unwrap();
        let job = gate.finished(&id);
        assert_eq!(job["status"], "succeeded", "{args}: {job}");
        let report: BuildReport = serde_json::from_value(job["result"]["value"].clone()).unwrap();
        assert_eq!(report.profile, BuildProfileId(profile.into()));
        assert_eq!(report.result, BuildResultKind::Succeeded);
        assert_eq!(report.errors, Vec::<String>::new());
        assert!(!report.duration.is_zero(), "{job}");
        let output = if args.contains("outputPath") {
            "artifacts/player"
        } else {
            ""
        };
        assert_eq!(report.output_path, output);
        gate.owner.stop().unwrap();
    }
}

#[test]
fn cancelling_a_run_of_the_build_route_stops_the_build() {
    for (args, _) in BUILDS {
        let gate = Gate::start();
        let id = gate.run(routes::api::PROJECT_BUILD, serde_json::from_str(args).unwrap());
        gate.entered.recv_timeout(WAIT).unwrap();
        gate.run(routes::api::EDITOR_SESSION_JOBS_CANCEL, json!({"jobId":id}));
        gate.cancelled.recv_timeout(WAIT).unwrap();
        let job = gate.finished(&id);
        assert_eq!(job["status"], "cancelled", "{args}: {job}");
        assert_eq!(job["result"]["error"]["code"], "cancelled", "{args}: {job}");
        gate.owner.stop().unwrap();
    }
}

const NO_TOOLCHAIN: &str = "No toolchain can build this.";

/// A runner that finds no toolchain to work with.
struct NoToolchain;

impl RouteRunner for NoToolchain {
    fn prepare(&self, _: &str, _: &'static str, _: Value) -> Result<RouteWorker, RouteWorkerError> {
        Err(failed(NO_TOOLCHAIN))
    }

    fn run(
        &self,
        _: &RouteWorker,
        _: &mpsc::Receiver<acacia_editor_protocol::jobs::JobId>,
        _: &BuildCancelHandle,
        _: &mut dyn FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        unreachable!("a route that was not prepared does not run")
    }
}

#[test]
fn a_build_that_cannot_start_is_one_failed_run_with_the_reason() {
    let gate = Gate::start();
    let handle = gate.owner.handle();
    handle.with_services(|services| services.background().set_route_runner(Arc::new(NoToolchain)));
    let id = gate.run(routes::api::PROJECT_BUILD, json!({"target":"web"}));
    let job = gate.finished(&id);
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["result"]["error"]["message"], NO_TOOLCHAIN, "{job}");
    let tasks = handle.read().snapshot.run_jobs.clone();
    let ids: Vec<_> = tasks.iter().map(|task| json!(task.id)).collect();
    assert_eq!(ids, [id], "the build has no run besides the one that asked for it");
    gate.owner.stop().unwrap();
}

/// A script build that lasts until the test ends it.
struct GatedScripts(Mutex<mpsc::Receiver<()>>);

impl ScriptBuilder for GatedScripts {
    fn run(
        &self,
        _: &BuildScriptsParams,
        _: &BuildCancelHandle,
        _: bool,
        _: &mut dyn FnMut(acacia_editor::project::ScriptBuildProgress<'_>),
    ) -> Result<BuildOutcome, EditorProjectError> {
        self.0.lock().unwrap().recv().unwrap();
        Ok(BuildOutcome {
            output_dir: "unused-fixture-output".into(),
            editor_metadata: Some(acacia_editor::project::EditorScriptMetadata {
                behaviors: Vec::new(),
                reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                    &Default::default(),
                ),
                descriptor_warning: None,
                descriptor_level: None,
            }),
            info_message: "Built the fixture's scripts.".into(),
            script_assembly_path: None,
        })
    }
}

#[test]
fn a_run_of_the_script_build_waits_and_ends_with_its_report() {
    let gate = Gate::start();
    std::fs::write(
        gate.project.path().join("follow.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let (release, released) = mpsc::channel();
    gate.owner.handle().with_services(|services| {
        services
            .background()
            .set_script_builder(Arc::new(GatedScripts(Mutex::new(released))));
    });

    let id = gate.run(routes::api::PROJECT_SCRIPTS_BUILD, json!({}));
    let busy = gate.finished(&gate.run(routes::api::PROJECT_SCRIPTS_BUILD, json!({})));
    assert_eq!(busy["status"], "failed", "the first build holds the lease: {busy}");
    assert_eq!(gate.job(&id)["status"], "running");
    release.send(()).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(
        job["result"]["value"],
        json!({
            "message":"Built the fixture's scripts.",
            "outputDir":"unused-fixture-output",
            "scriptAssembly":null,
            "behaviors":[],
            "descriptorWarning":null
        }),
        "{job}"
    );

    let started = gate.dispatch(routes::api::PROJECT_SCRIPTS_BUILD, json!({}));
    assert_eq!(
        started,
        json!({"jobId":gate.run_id(3),"message":"Build Scripts started."})
    );
    release.send(()).unwrap();
    assert_eq!(gate.finished(&started["jobId"])["result"], job["result"]);
    gate.owner.stop().unwrap();
}

#[test]
fn a_script_build_with_nothing_to_build_reports_that() {
    let gate = Gate::start();
    let message = acacia_editor::project::NO_SCRIPT_BUILD_MESSAGE;
    let id = gate.run(routes::api::PROJECT_SCRIPTS_BUILD, json!({}));
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(
        job["result"]["value"],
        json!({"message":message,"outputDir":null,"scriptAssembly":null,"behaviors":[],"descriptorWarning":null}),
        "{job}"
    );
    let started = gate.dispatch(routes::api::PROJECT_SCRIPTS_BUILD, json!({}));
    assert_eq!(started, json!({"jobId":null,"message":message}));
    gate.owner.stop().unwrap();
}

#[test]
fn cancelling_an_invocation_reaches_the_job_it_follows() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    gate.dispatch(
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":id}}),
    );
    gate.cancelled.recv_timeout(WAIT).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["result"]["results"][0]["error"]["code"], "cancelled");
    assert!(!gate.created_after_build());
    gate.owner.stop().unwrap();
}

#[test]
fn a_failed_job_fails_the_invocation_with_the_reason() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    gate.release.send(Err(7)).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "failed", "{job}");
    let message = job["result"]["results"][0]["error"]["message"].as_str().unwrap();
    assert!(message.contains("exited with code 7"), "{job}");
    assert!(!gate.created_after_build());
    gate.owner.stop().unwrap();
}

#[test]
fn stopping_the_session_does_not_wait_for_a_followed_job() {
    let gate = Gate::start();
    gate.run_build_then_create();
    gate.owner.stop().unwrap();
    gate.cancelled.recv_timeout(WAIT).unwrap();
}

#[test]
fn closing_a_headless_editor_settles_followed_jobs_before_it_stops() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    let closed = gate.dispatch("run", json!({"operation":routes::api::EDITOR_SESSION_CLOSE}));
    assert_eq!(closed["status"], "succeeded", "{closed}");
    assert_eq!(closed["result"]["value"], json!({"closing":true}), "{closed}");
    gate.cancelled.recv_timeout(WAIT).unwrap();
    let (done_tx, done_rx) = mpsc::channel();
    let waiter = std::thread::spawn({
        let handle = gate.owner.handle();
        move || {
            handle.wait_until_stopped(None);
            let _ = done_tx.send(());
        }
    });
    done_rx.recv_timeout(WAIT).unwrap();
    waiter.join().unwrap();
    assert_eq!(
        gate.owner.handle().with_services(|services| services.stop_requested()),
        Some(true)
    );
    assert_eq!(gate.job(&id)["status"], "cancelled");
    gate.owner.stop().unwrap();
}

#[test]
fn a_pending_reload_cancels_handlers_and_holds_batches_between_steps() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let handler = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"}));
    let batch = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"First"}},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Second"}}
        ]}),
    );
    let batch = serde_json::to_value(batch.value).unwrap();
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 1);

    assert!(services.reload_extensions(None).unwrap().is_none());
    let handler = finish(&services, serde_json::to_value(handler.value).unwrap());
    assert_eq!(handler["status"], "cancelled");
    assert_eq!(
        services.session().borrow().snapshot().nodes.len(),
        before + 1,
        "the batch's next step waits for the reloaded code"
    );

    assert!(services.take_pending_extension_reload().is_some());
    assert_eq!(finish(&services, batch)["status"], "succeeded");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 2);
    services.shutdown_with_host();
}

#[test]
fn a_held_batch_still_answers_cancellation() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let handler = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"}));
    let batch = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"First"}},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ]}),
    );
    let batch = serde_json::to_value(batch.value).unwrap();
    assert!(services.reload_extensions(None).unwrap().is_none());
    finish(&services, serde_json::to_value(handler.value).unwrap());
    invoke(
        &services,
        "run",
        json!({"operation":routes::api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":batch["jobId"]}}),
    );
    assert_eq!(finish(&services, batch)["status"], "cancelled");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 1);
    services.shutdown_with_host();
}

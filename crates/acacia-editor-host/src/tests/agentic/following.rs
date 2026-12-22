use super::*;
use crate::{builds::PlatformBuilder, session_thread::SessionThread};
use acacia_editor::project::{
    BuildCancelHandle, PlatformBuildError, PlatformBuildParams, PlatformBuildSummary, PlayerBuildOptions,
};
use std::{
    sync::{Arc, Mutex, mpsc},
    task::Waker,
    time::{Duration, Instant},
};

pub(super) const WAIT: Duration = Duration::from_secs(30);

/// What a [`GatedBuilder`] reports once it runs.
pub(super) const GATED: &str = "The build waits at the gate.";

/// A build that lasts until the test ends it, the job is cancelled or its
/// [`Gate`] is gone.
struct GatedBuilder {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<Result<(), i32>>>,
    cancelled: mpsc::Sender<()>,
}

impl PlatformBuilder for GatedBuilder {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<PlatformBuildParams, PlatformBuildError> {
        Ok(PlatformBuildParams {
            project_dir: project.into(),
            acacia_bin: "unused-fixture-cli".into(),
            options: PlayerBuildOptions {
                target: Some(target.into()),
                profile: profile.into(),
                ..Default::default()
            },
            run,
        })
    }

    fn run(
        &self,
        _: &PlatformBuildParams,
        cancel: &BuildCancelHandle,
        report: &mut dyn FnMut(String),
    ) -> Result<PlatformBuildSummary, PlatformBuildError> {
        report(GATED.into());
        self.entered.send(()).unwrap();
        let release = self.release.lock().unwrap();
        loop {
            if cancel.is_cancelled() {
                let _ = self.cancelled.send(());
                return Err(PlatformBuildError::Cancelled);
            }
            match release.recv_timeout(Duration::from_millis(2)) {
                Ok(Ok(())) => {
                    return Ok(PlatformBuildSummary {
                        label: "web (dev)".into(),
                    });
                }
                Ok(Err(code)) => return Err(PlatformBuildError::NonZeroExit { code: Some(code) }),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(PlatformBuildError::Cancelled),
            }
        }
    }
}

/// A running session whose player builds go through a [`GatedBuilder`].
pub(super) struct Gate {
    /// Dropped before `owner`, whose thread may be waiting for the build.
    pub(super) release: mpsc::Sender<Result<(), i32>>,
    pub(super) owner: SessionThread,
    pub(super) entered: mpsc::Receiver<()>,
    pub(super) cancelled: mpsc::Receiver<()>,
    _project: tempfile::TempDir,
}

impl Gate {
    pub(super) fn start() -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"follow\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]\n",
        )
        .unwrap();
        let root = project.path().display().to_string();
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let (cancelled_tx, cancelled) = mpsc::channel();
        let builder = GatedBuilder {
            entered: entered_tx,
            release: Mutex::new(release_rx),
            cancelled: cancelled_tx,
        };
        let owner = SessionThread::spawn_services(move || {
            let mut state = EditorState::default();
            state.set_project("Follow", root, "Loaded");
            state.new_world("assets/worlds/main.acacia");
            let services = fixture_with(state);
            services.background().set_platform_builder(Arc::new(builder));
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
            _project: project,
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

    pub(super) fn run_build_then_create(&self) -> Value {
        let submitted = self.dispatch(
            "run",
            json!({"batch":[
                {"operation":routes::api::PROJECT_BUILD,"args":{"target":"web"}},
                {"operation":"fixture.agentic.create","args":{"name":"After build"}}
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
    assert_eq!(
        job["result"]["results"][0]["value"]["message"], "Build succeeded: web (dev).",
        "{job}"
    );
    assert!(gate.created_after_build());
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
fn a_headless_stop_settles_followed_jobs_before_it_is_ready() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    gate.dispatch("agentic.stop", json!({}));
    gate.cancelled.recv_timeout(WAIT).unwrap();
    let deadline = Instant::now() + WAIT;
    while gate.owner.handle().with_services(|services| services.stop_requested()) != Some(true) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(gate.job(&id)["status"], "cancelled");
    gate.owner.stop().unwrap();
}

#[test]
fn a_pending_reload_cancels_handlers_and_holds_batches_between_steps() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let handler = invoke(&services, "run", json!({"operation":"fixture.agentic.pending"}));
    let batch = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"fixture.agentic.create","args":{"name":"First"}},
            {"operation":"fixture.agentic.create","args":{"name":"Second"}}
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
    let handler = invoke(&services, "run", json!({"operation":"fixture.agentic.pending"}));
    let batch = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"fixture.agentic.create","args":{"name":"First"}},
            {"operation":"fixture.agentic.create","args":{"name":"Never"}}
        ]}),
    );
    let batch = serde_json::to_value(batch.value).unwrap();
    assert!(services.reload_extensions(None).unwrap().is_none());
    finish(&services, serde_json::to_value(handler.value).unwrap());
    let panel = services
        .session()
        .borrow()
        .jobs()
        .into_iter()
        .find(|job| job.label == batch["jobId"])
        .unwrap();
    services.session().borrow_mut().cancel_job(panel.id);
    assert_eq!(finish(&services, batch)["status"], "cancelled");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 1);
    services.shutdown_with_host();
}

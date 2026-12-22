use super::following::{GATED, Gate, WAIT};
use super::*;
use acacia_editor::session::{
    EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobSnapshot, EditorJobStatus,
};
use std::time::{Duration, Instant};

impl Gate {
    /// The id of the run this session made as its `sequence`th.
    fn run_id(&self, sequence: u64) -> Value {
        let session = self.dispatch("agentic.session", json!({}));
        json!(format!("{}:{sequence}", session["session"].as_str().unwrap()))
    }

    /// Start a build as the editor's windows and C# do, by dispatching its
    /// route, and answer with the session job it names.
    fn build(&self) -> EditorJobId {
        let started = self.dispatch(routes::api::PROJECT_BUILD, json!({"target":"web"}));
        self.entered.recv_timeout(WAIT).unwrap();
        EditorJobId::from_u64(started["jobId"].as_u64().unwrap())
    }

    /// Set how far the running build is, and answer with its session job. The
    /// build's start sets its progress too, so this waits for what the builder
    /// reports after it.
    fn progress(&self, percent: u8, message: &'static str) -> EditorJobSnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            let set = self.owner.handle().with_session(move |session| {
                let console = session.snapshot().console_entries;
                console.iter().find(|entry| entry.message == GATED)?;
                let mut jobs = session.jobs().into_iter();
                let build = jobs.find(|job| job.kind == EditorJobKind::Custom("PlatformBuild".into()))?;
                session.update_job_progress(build.id, percent, message);
                session.job(build.id)
            });
            if let Some(job) = set.unwrap() {
                return job;
            }
            assert!(Instant::now() < deadline, "the session never took in the build's start");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_build_no_run_started_is_a_run_job_with_the_build_s_progress_and_end() {
    let gate = Gate::start();
    let build = gate.build();
    let id = gate.run_id(1);
    let session_job = gate.progress(40, "Compiling scripts.");
    assert_eq!(session_job.id, build);
    let job = gate.job(&id);
    assert_eq!(job["status"], "running", "{job}");
    assert_eq!(job["label"], json!(session_job.label));
    assert_eq!(job["progressPercent"], 40);
    assert_eq!(job["message"], "Compiling scripts.");
    assert_eq!(job["queuedAtMs"], json!(session_job.queued_at_ms));
    assert_eq!(job["startedAtMs"], json!(session_job.started_at_ms));

    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["progressPercent"], 100);
    assert_eq!(job["message"], "Build succeeded: web (dev).");
    assert_eq!(job["result"]["value"]["message"], "Build succeeded: web (dev).");
    assert!(job["durationMs"].is_number(), "{job}");
    gate.owner.stop().unwrap();
}

#[test]
fn cancelling_the_run_job_of_a_build_stops_the_build() {
    let gate = Gate::start();
    gate.build();
    let id = gate.run_id(1);
    gate.dispatch(
        "run",
        json!({"operation":routes::api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":id}}),
    );
    gate.cancelled.recv_timeout(WAIT).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["cancellationRequested"], true);
    gate.owner.stop().unwrap();
}

#[test]
fn a_failed_build_fails_its_run_job_with_the_reason() {
    let gate = Gate::start();
    gate.build();
    gate.release.send(Err(7)).unwrap();
    let job = gate.finished(&gate.run_id(1));
    assert_eq!(job["status"], "failed", "{job}");
    assert!(job["message"].as_str().unwrap().contains("exited with code 7"), "{job}");
    gate.owner.stop().unwrap();
}

#[test]
fn a_build_a_run_started_is_that_run_s_step_and_no_job_of_its_own() {
    let gate = Gate::start();
    let id = gate.run_build_then_create();
    assert_eq!(id, gate.run_id(1));
    gate.progress(60, "Compiling scripts.");
    let job = gate.job(&id);
    assert_eq!(job["label"], "Acacia.Project.Build and 1 more", "{job}");
    assert_eq!(job["progressPercent"], 30, "the build is the first of two steps: {job}");
    assert_eq!(job["message"], "Compiling scripts.");
    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["message"], "Completed Acacia.Project.Build and 1 more.");

    let other = gate
        .owner
        .handle()
        .dispatch(acacia_editor_protocol::agentic::request("observe", json!({"jobId":gate.run_id(2)})).unwrap());
    assert!(!other.is_success(), "{other:?}");
    gate.owner.stop().unwrap();
}

#[test]
fn a_build_that_holds_the_session_thread_is_shown_while_it_runs() {
    let gate = Gate::start();
    let id = gate.run_id(1);
    let handle = gate.owner.handle();
    let session = handle.clone();
    let build = std::thread::spawn(move || {
        session.dispatch(
            acacia_editor_protocol::agentic::request(
                routes::api::PROJECT_BUILD,
                json!({"id":"linux-dev","options":{"waitForCompletion":true}}),
            )
            .unwrap(),
        )
    });
    gate.entered.recv_timeout(WAIT).unwrap();
    // The build may run a moment before its job is posted.
    let deadline = Instant::now() + WAIT;
    let observe = || acacia_editor_protocol::agentic::request("observe", json!({"jobId":id})).unwrap();
    while !handle.dispatch(observe()).is_success() {
        assert!(Instant::now() < deadline, "the build has no job");
        std::thread::sleep(Duration::from_millis(5));
    }
    let job = gate.job(&id);
    assert!(matches!(job["status"].as_str(), Some("queued" | "running")), "{job}");
    gate.release.send(Ok(())).unwrap();
    let report = build.join().unwrap();
    assert!(report.is_success(), "{report:?}");
    assert_eq!(gate.finished(&id)["status"], "succeeded");
    gate.owner.stop().unwrap();
}

fn queue(services: &EditorServices) -> EditorJobId {
    services.session().borrow_mut().enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Import hero.txt")
            .with_operation(EditorJobOperation::Background),
    )
}

fn pump(services: &EditorServices) {
    jobs::pump(
        services,
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
    );
}

#[test]
fn the_editor_s_own_jobs_leave_every_submission_slot_free() {
    let services = fixture();
    for _ in 0..64 {
        queue(&services);
    }
    pump(&services);
    let submitted = invoke(
        &services,
        "run",
        json!({"operation":"fixture.agentic.create","args":{"name":"Accepted"}}),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    services.shutdown_with_host();
}

#[test]
fn a_session_job_is_forgotten_with_the_run_that_stood_for_it() {
    let services = fixture();
    let oldest = queue(&services);
    services.session().borrow_mut().complete_job(oldest, "Imported.");
    for _ in 0..128 {
        let job = queue(&services);
        services.session().borrow_mut().complete_job(job, "Imported.");
        pump(&services);
        pump(&services);
    }
    let session = services.session().borrow();
    assert!(session.job(oldest).is_none());
    assert_eq!(session.jobs().len(), 128);
    drop(session);
    services.shutdown_with_host();
}

#[test]
fn a_job_the_project_closed_on_ends_its_run_as_cancelled() {
    let gate = Gate::start();
    let build = gate.build();
    let id = gate.run_id(1);
    gate.owner.handle().with_session(move |session| {
        session.cancel_job(build);
        session.clear_finished_jobs();
        assert_ne!(session.job(build).map(|job| job.status), Some(EditorJobStatus::Running));
    });
    let job = gate.finished(&id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["message"], "The project closed before this job finished");
    gate.owner.stop().unwrap();
}

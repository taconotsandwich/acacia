use super::following::{GATED, Gate, WAIT};
use super::*;
use acacia_editor::session::{EditorJobId, EditorJobKind, EditorJobSnapshot, EditorJobStatus, RunJobSnapshot};
use std::time::{Duration, Instant};

impl Gate {
    /// The id of the run this session made as its `sequence`th.
    pub(super) fn run_id(&self, sequence: u64) -> Value {
        let session = self.dispatch(routes::api::EDITOR_SESSION_STATUS, json!({}));
        json!(format!("{}:{sequence}", session["session"].as_str().unwrap()))
    }

    /// Start a build as the editor's windows and C# do, by dispatching its
    /// route, and answer with the run job it names.
    fn build(&self) -> Value {
        let started = self.dispatch(routes::api::PROJECT_BUILD, json!({"target":"web"}));
        self.entered.recv_timeout(WAIT).unwrap();
        assert_eq!(started["message"], "Building player.", "{started}");
        started["jobId"].clone()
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

    /// The run jobs the Tasks panel shows.
    fn tasks(&self) -> Vec<RunJobSnapshot> {
        self.owner.handle().read().snapshot.run_jobs.clone()
    }

    /// The Tasks panel's jobs once `done` holds for them.
    fn tasks_when(&self, done: impl Fn(&[RunJobSnapshot]) -> bool) -> Vec<RunJobSnapshot> {
        let deadline = Instant::now() + WAIT;
        loop {
            let tasks = self.tasks();
            if done(&tasks) {
                return tasks;
            }
            assert!(Instant::now() < deadline, "{tasks:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_build_no_run_started_is_a_run_job_with_the_build_s_progress_and_end() {
    let gate = Gate::start();
    let id = gate.build();
    assert_eq!(id, gate.run_id(1));
    let session_job = gate.progress(40, "Compiling scripts.");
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
    assert_eq!(job["result"]["value"]["profile"], "web-dev", "{job}");
    assert_eq!(job["result"]["value"]["result"], "Succeeded", "{job}");
    assert!(job["durationMs"].is_number(), "{job}");
    gate.owner.stop().unwrap();
}

#[test]
fn the_tasks_panel_and_an_agent_see_the_same_job_and_progress() {
    let gate = Gate::start();
    gate.build();
    gate.progress(40, "Compiling scripts.");
    let tasks = gate.tasks_when(|tasks| tasks.iter().any(|task| task.progress_percent == 40));
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    let job = gate.job(&json!(tasks[0].id));
    assert_eq!(job["status"], "running", "{job}");
    assert_eq!(tasks[0].status, EditorJobStatus::Running);
    assert_eq!(job["label"], json!(tasks[0].label));
    assert_eq!(job["progressPercent"], 40);
    assert_eq!(job["message"], json!(tasks[0].message));
    assert_eq!(job["queuedAtMs"], json!(tasks[0].queued_at_ms));
    assert_eq!(job["startedAtMs"], json!(tasks[0].started_at_ms));

    let events = gate.dispatch("observe", json!({"limit":100}));
    let event = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|event| event["topic"] == "jobs.changed")
        .unwrap();
    assert_eq!(event["data"][0]["id"], job["jobId"], "{event}");
    assert_eq!(event["data"][0]["progressPercent"], 40);

    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&job["jobId"]);
    let tasks = gate.tasks_when(|tasks| tasks[0].status == EditorJobStatus::Succeeded);
    assert_eq!(tasks[0].progress_percent, 100);
    assert_eq!(job["message"], json!(tasks[0].message));
    assert_eq!(job["durationMs"], json!(tasks[0].duration_ms));
    gate.owner.stop().unwrap();
}

#[test]
fn a_task_cleared_from_the_panel_stays_an_agent_s_to_observe() {
    let gate = Gate::start();
    let id = gate.build();
    gate.release.send(Ok(())).unwrap();
    gate.finished(&id);
    let handle = gate.owner.handle();
    handle.command(|session| session.clear_finished_run_jobs()).unwrap();
    assert!(gate.tasks().is_empty());
    handle.with_session(|_| ()).unwrap();
    assert!(gate.tasks().is_empty(), "a cleared job does not come back");
    assert_eq!(gate.job(&id)["status"], "succeeded");
    gate.owner.stop().unwrap();
}

#[test]
fn cancelling_the_run_job_of_a_build_stops_the_build() {
    let gate = Gate::start();
    let id = gate.build();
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
    let id = gate.build();
    gate.release.send(Err(7)).unwrap();
    let job = gate.finished(&id);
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
fn code_a_run_calls_gets_the_run_job_of_the_build_it_starts() {
    let gate = Gate::start();
    let id = gate.run("Fixture.Editor.Session.Build", json!({}));
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    let build = &job["result"]["value"]["jobId"];
    assert_eq!(*build, gate.run_id(2), "{job}");
    gate.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(gate.job(build)["status"], "running");
    gate.release.send(Ok(())).unwrap();
    assert_eq!(gate.finished(build)["result"]["value"]["profile"], "web-dev");
    gate.owner.stop().unwrap();
}

#[test]
fn a_build_that_holds_the_session_thread_is_shown_while_it_runs() {
    let gate = Gate::start();
    let id = gate.run_id(1);
    let handle = gate.owner.handle();
    let build = std::thread::spawn(move || {
        handle.dispatch(
            acacia_editor_protocol::agentic::request(
                routes::api::PROJECT_BUILD,
                json!({"id":"linux-dev","options":{"waitForCompletion":true}}),
            )
            .unwrap(),
        )
    });
    gate.entered.recv_timeout(WAIT).unwrap();
    let tasks = gate.tasks_when(|tasks| !tasks.is_empty());
    assert_eq!(json!(tasks[0].id), id);
    let job = gate.job(&id);
    assert!(matches!(job["status"].as_str(), Some("queued" | "running")), "{job}");
    gate.release.send(Ok(())).unwrap();
    let report = build.join().unwrap();
    assert!(report.is_success(), "{report:?}");
    assert_eq!(gate.finished(&id)["status"], "succeeded");
    gate.owner.stop().unwrap();
}

fn queue(services: &EditorServices) -> EditorJobId {
    let mut session = services.session().borrow_mut();
    session.enqueue_job(EditorJobKind::ImportAssets, "Import hero.txt")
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
        json!({"operation":"Fixture.Editor.Session.Create","args":{"name":"Accepted"}}),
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
    assert_eq!(session.run_jobs().len(), 128);
    drop(session);
    services.shutdown_with_host();
}

#[test]
fn a_job_the_project_closed_on_ends_its_run_as_cancelled() {
    let gate = Gate::start();
    let id = gate.build();
    let build = gate.progress(40, "Compiling scripts.").id;
    gate.owner.handle().with_session(move |session| {
        session.cancel_job(build);
        session.forget_finished_job(build);
    });
    let job = gate.finished(&id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["message"], "The project closed before this job finished");
    gate.owner.stop().unwrap();
}

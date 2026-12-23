//! Project routes the `acacia` command line does for an editor that has the
//! project open, as runs, batches and calls of editor code.

use super::following::{Gate, WAIT};
use super::*;
use crate::test_support::route_runner::{failed, fixture_runner};
use acacia_editor::project::RouteWorkerError;
use acacia_editor_protocol::jobs::{JobStatus, JobStore};
use routes::api;

const BUSY: &str = "A build is already running.";

/// Have the session's workers write the record of the run they work for, as the
/// command line does: `made` and, for a worker that fails, why.
fn record_with(gate: &Gate, made: Value, failure: Option<&'static str>) {
    gate.owner
        .handle()
        .with_services(move |services| {
            services
                .background()
                .set_route_runner(fixture_runner(move |worker, run, _, _| {
                    let run = run.recv().expect("the session names the run");
                    let store = JobStore::of_worker(&worker.project_dir);
                    let mut job = JobStore::read(&worker.project_dir, run.as_str()).expect("the run's record");
                    assert_eq!(job.status, JobStatus::Running, "the record precedes the work");
                    let mut result = json!({"value":made});
                    if let Some(message) = failure {
                        result["error"] = json!({"code":"failed","message":message});
                    }
                    job.status = if failure.is_some() {
                        JobStatus::Failed
                    } else {
                        JobStatus::Succeeded
                    };
                    job.result = Some(result);
                    store.write(&job).expect("the worker's record");
                    match failure {
                        Some(message) => Err(RouteWorkerError::RouteFailed {
                            message: message.into(),
                            value: Some(made.clone()),
                        }),
                        None => Ok(made.clone()),
                    }
                }));
        })
        .unwrap();
}

#[test]
fn a_run_of_a_project_route_works_in_the_command_line_under_the_lease() {
    let gate = Gate::start();
    let id = gate.run(api::PROJECT_CHECK, json!({}));
    let worker = gate.entered.recv_timeout(WAIT).unwrap();
    assert_eq!((worker.api, &worker.arguments), (api::PROJECT_CHECK, &json!({})));
    assert_eq!(worker.project_dir, gate.project.path());
    assert_eq!(gate.job(&id)["status"], "running");

    for (api, arguments) in [
        (api::PROJECT_BUILD, json!({"target":"web"})),
        (api::PROJECT_BUILD, json!({"id":"linux-dev"})),
        (api::PROJECT_CLEAN, json!({"id":"linux-dev"})),
        (api::PROJECT_DOCTOR, json!({})),
    ] {
        let refused = gate.finished(&gate.run(api, arguments));
        assert_eq!(refused["status"], "failed", "{refused}");
        let message = refused["result"]["error"]["message"].as_str().unwrap();
        assert!(message.contains("already running"), "{api}: {refused}");
    }

    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"], json!({"value":{"made":api::PROJECT_CHECK}}));
    gate.owner.stop().unwrap();
}

#[test]
fn a_second_build_is_refused_while_one_runs() {
    let gate = Gate::start();
    let first = gate.run(api::PROJECT_BUILD, json!({"target":"web"}));
    let worker = gate.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(worker.api, api::PROJECT_BUILD);
    assert_eq!(worker.arguments["target"], "web");

    let second = gate.finished(&gate.run(api::PROJECT_BUILD, json!({"target":"web"})));
    assert_eq!(second["status"], "failed", "{second}");
    assert_eq!(second["result"]["error"]["message"], BUSY, "{second}");
    assert_eq!(gate.job(&first)["status"], "running");
    assert!(gate.entered.try_recv().is_err(), "the refused build started a worker");

    gate.release.send(Ok(())).unwrap();
    assert_eq!(gate.finished(&first)["status"], "succeeded");
    let third = gate.run(api::PROJECT_BUILD, json!({"target":"web"}));
    gate.entered.recv_timeout(WAIT).unwrap();
    gate.release.send(Ok(())).unwrap();
    assert_eq!(gate.finished(&third)["status"], "succeeded", "the lease is free again");
    gate.owner.stop().unwrap();
}

#[test]
fn a_build_in_a_worker_writes_the_record_of_the_editor_s_job() {
    let report = json!({
        "profile":"web-dev", "result":"Succeeded", "outputPath":"dist/web", "durationMs":3000.0,
        "warnings":["unused asset"], "errors":[], "stages":[]
    });
    let gate = Gate::start();
    record_with(&gate, report.clone(), None);
    let id = gate.run(api::PROJECT_BUILD, json!({"target":"web"}));
    let job = gate.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"], json!({"value":report}), "{job}");
    let record = JobStore::read(gate.project.path(), id.as_str().unwrap()).unwrap();
    assert_eq!(record.status, JobStatus::Succeeded);
    assert_eq!(record.result, Some(json!({"value":report})));
    gate.owner.stop().unwrap();
}

#[test]
fn a_worker_that_fails_keeps_what_it_made_beside_the_reason() {
    let gate = Gate::start();
    record_with(&gate, json!({"errors":2}), Some("Found 2 errors."));
    let id = gate.run(api::PROJECT_CHECK, json!({}));
    let job = gate.finished(&id);
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["result"]["value"], json!({"errors":2}), "{job}");
    assert_eq!(job["result"]["error"]["message"], "Found 2 errors.", "{job}");
    let record = JobStore::read(gate.project.path(), id.as_str().unwrap()).unwrap();
    assert_eq!(record.status, JobStatus::Failed);
    assert_eq!(json!(record.result), job["result"]);
    gate.owner.stop().unwrap();
}

#[test]
fn a_batch_goes_on_after_a_worker_ended_the_record_it_wrote() {
    let gate = Gate::start();
    record_with(&gate, json!({"removed":["dist"]}), None);
    let submitted = gate.dispatch(
        "run",
        json!({"batch":[
            {"operation":api::PROJECT_CLEAN,"args":{"id":"linux-dev"}},
            {"operation":api::PROJECT_CLEAN,"args":{"id":"web-dev"}}
        ]}),
    );
    let id = &submitted["jobId"];
    let job = gate.finished(id);
    assert_eq!(job["status"], "succeeded", "{job}");
    for step in 0..2 {
        assert_eq!(
            job["result"]["results"][step]["value"],
            json!({"removed":["dist"]}),
            "{job}"
        );
    }
    let record = JobStore::read(gate.project.path(), id.as_str().unwrap()).unwrap();
    assert_eq!(record.status, JobStatus::Succeeded);
    assert_eq!(json!(record.result), job["result"]);
    gate.owner.stop().unwrap();
}

#[test]
fn cancelling_a_run_of_a_project_route_stops_its_worker() {
    let gate = Gate::start();
    let id = gate.run(api::PROJECT_RUN, json!({}));
    gate.entered.recv_timeout(WAIT).unwrap();
    gate.run(api::EDITOR_SESSION_JOBS_CANCEL, json!({"jobId":id}));
    gate.cancelled.recv_timeout(WAIT).unwrap();
    let job = gate.finished(&id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(job["result"]["error"]["code"], "cancelled", "{job}");
    gate.owner.stop().unwrap();
}

#[test]
fn editor_code_waits_for_the_value_of_a_route_that_is_no_job() {
    let gate = Gate::start();
    record_with(&gate, json!({"removed":["dist"]}), None);
    let cleaned = gate.dispatch(api::PROJECT_CLEAN, json!({"id":"linux-dev"}));
    assert_eq!(cleaned, json!({"removed":["dist"]}));

    let handle = gate.owner.handle();
    handle
        .with_services(|services| {
            services
                .background()
                .set_route_runner(fixture_runner(|_, _, _, _| Err(failed("The folder is in use."))));
        })
        .unwrap();
    let request = acacia_editor_protocol::agentic::request(api::PROJECT_CLEAN, json!({"id":"linux-dev"})).unwrap();
    let refused = handle.dispatch(request);
    assert_eq!(refused.error.unwrap().message, "The folder is in use.");
    gate.owner.stop().unwrap();
}

#[test]
fn editor_code_gets_the_job_of_a_job_route_at_once() {
    let gate = Gate::start();
    let started = gate.dispatch(api::PROJECT_TEST_RUN, json!({}));
    gate.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(started["message"], "Running Acacia.Project.Test.Run.");
    assert_eq!(started["jobId"], gate.run_id(1));
    assert_eq!(gate.job(&started["jobId"])["status"], "running");
    gate.release.send(Ok(())).unwrap();
    let job = gate.finished(&started["jobId"]);
    assert_eq!(job["result"]["value"], json!({"made":api::PROJECT_TEST_RUN}), "{job}");
    gate.owner.stop().unwrap();
}

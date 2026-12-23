use std::path::Path;

use acacia_editor_protocol::{
    agentic::refusal_of,
    jobs::{JobStore, new_session_id},
    routes::api,
};

use super::*;
use crate::tests::launcher_in;
use crate::tests::open_editor::{SESSION, project, value, with_editor};

/// A host that is asked nothing of the launcher, whose folder is not there.
fn host(project: Option<&Path>, editor: Option<EditorClient>) -> RouteHost {
    let project = project.map(Path::to_owned);
    RouteHost {
        launcher: LauncherStore::at("/nowhere"),
        jobs: Arc::new(HostedJobs::of(project.clone())),
        project,
        editor,
    }
}

fn ask(host: &RouteHost, call: ToolCall) -> Result<EditorHostResponse, HostError> {
    acacia_editor_client::block_on(host.answer(call)).unwrap()
}

/// What `host` answers a call it does not refuse.
fn answer(host: &RouteHost, call: ToolCall) -> Value {
    let response = ask(host, call).unwrap();
    assert!(refusal_of(&response).is_none(), "{response:?}");
    serde_json::to_value(response.value).unwrap()
}

fn refusal(host: &RouteHost, call: ToolCall) -> String {
    let response = ask(host, call).unwrap();
    refusal_of(&response).unwrap_or_else(|| panic!("{response:?}")).code
}

fn run(arguments: Value) -> ToolCall {
    ToolCall::Run(serde_json::from_value(arguments).unwrap())
}

fn observe(arguments: Value) -> ToolCall {
    ToolCall::Observe(serde_json::from_value(arguments).unwrap())
}

fn check() -> ToolCall {
    run(json!({"operation":api::PROJECT_CHECK,"args":{"source":"invalid node"}}))
}

fn cancel(id: &Value) -> Value {
    json!({"operation":api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":id}})
}

/// The job `id` once the events tell its end, past those that tell of others.
fn ended(host: &RouteHost, id: &Value) -> Value {
    let mut cursor = Value::Null;
    loop {
        let look = json!({"jobId":id,"topic":"job.completed","cursor":cursor,"waitMs":10_000});
        let mut page = answer(host, observe(look));
        if page["job"]["status"] != "running" {
            return page["job"].take();
        }
        assert_ne!(page["events"], json!([]), "the job never ends: {page}");
        cursor = page["cursor"].take();
    }
}

#[test]
fn without_an_editor_a_project_run_is_a_job_to_observe() {
    let project = project();
    let host = host(Some(project.path()), None);
    let started = answer(&host, check());
    assert_eq!(started["status"], "running", "{started}");
    assert_eq!(started["result"], Value::Null);
    let job = ended(&host, &started["jobId"]);
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["result"]["value"]["checked"], 1);
}

#[test]
fn a_launcher_run_acts_on_the_launcher_of_the_host() {
    let home = tempfile::tempdir().unwrap();
    let project = project();
    let manifest = "[project]\nname = 'listed'\n[engine.packages]\nenabled = []\n";
    std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
    let path = project.path().canonicalize().unwrap();
    let host = RouteHost {
        launcher: launcher_in(home.path()),
        ..host(None, None)
    };
    let done = |operation: &str, args: Value| {
        let job = answer(&host, run(json!({"operation":operation,"args":args})));
        let job = ended(&host, &job["jobId"]);
        assert_eq!(job["status"], "succeeded", "{job}");
        job["result"]["value"].clone()
    };
    done(api::LAUNCHER_PROJECTS_REGISTER, json!({"path":path}));
    let listed = done(api::LAUNCHER_PROJECTS_LIST, json!({}));
    assert_eq!(listed[0]["path"], json!(path), "{listed}");
}

#[test]
fn a_question_is_answered_in_place_of_a_job() {
    let project = project();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let artifact = store.add_artifact(&format!("{session}:1"), "kept").unwrap();
    let host = host(Some(project.path()), None);
    let read = |artifact: &str| run(json!({"operation":api::PROJECT_JOBS_READ_ARTIFACT,"args":{"artifact":artifact}}));
    let job = answer(&host, read(&artifact));
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["value"]["text"], "kept");
    assert_eq!(refusal(&host, read(&format!("{session}/9.json"))), "missing_artifact");
}

#[test]
fn a_job_of_this_server_stays_its_own_when_an_editor_opens() {
    let project = project();
    let host = host(Some(project.path()), None);
    let own = answer(&host, check())["jobId"].take();
    let theirs = json!({"theirs":true});
    let ((), requests) = with_editor(
        project.path(),
        |_| Some(value(theirs.clone())),
        || {
            assert_eq!(ended(&host, &own)["jobId"], own);
            assert_eq!(answer(&host, run(cancel(&own)))["jobId"], own);

            let other = json!(format!("{SESSION}:1"));
            for call in [
                check(),
                run(cancel(&other)),
                observe(json!({"jobId":other})),
                observe(json!({})),
            ] {
                assert_eq!(answer(&host, call.clone()), theirs, "{call:?}");
            }
        },
    );
    assert_eq!(requests.len(), 4, "{requests:?}");
}

#[test]
fn without_an_editor_the_events_are_those_of_this_server() {
    let host = host(None, None);
    let first = answer(&host, observe(json!({})));
    assert_eq!(first["events"], json!([]));
    let id = answer(&host, check())["jobId"].take();
    ended(&host, &id);
    let after = answer(&host, observe(json!({"cursor":first["cursor"]})));
    let topics: Vec<_> = after["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["topic"].as_str().unwrap())
        .collect();
    assert_eq!(topics, ["operation.completed", "job.completed"]);
    let foreign = observe(json!({"cursor":format!("{SESSION}:1")}));
    assert_eq!(refusal(&host, foreign), "session_changed");
}

#[test]
fn a_refusal_is_an_answer_and_a_lost_editor_is_none() {
    let project = project();
    let snapshot = || run(json!({"operation":api::EDITOR_SESSION_SNAPSHOT}));
    assert_eq!(refusal(&host(Some(project.path()), None), snapshot()), "wrong_scope");
    let nobody = EditorClient::targeted(project.path().join("missing.sock"), None);
    let error = ask(&host(None, Some(nobody)), snapshot()).unwrap_err();
    assert!(error.to_string().contains("cannot connect"), "{error}");
}

#[test]
fn a_reader_cancels_nothing() {
    let host = host(None, None);
    let id = answer(&host, check())["jobId"].take();
    let mut asked = cancel(&id);
    asked["readOnly"] = json!(true);
    assert_eq!(refusal(&host, run(asked)), "read_only");
    assert_eq!(ended(&host, &id)["cancellationRequested"], false);
}

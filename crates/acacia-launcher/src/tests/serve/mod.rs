use std::sync::Arc;

use acacia_editor_protocol::decode_response;
use acacia_editor_protocol::routes::registry_fingerprint;

use super::*;
use crate::test_support::store_in;

struct Fixture {
    _temp: tempfile::TempDir,
    routes: SocketRoutes,
    requests: Arc<Requests>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let requests = Arc::new(Requests::new(None));
        let routes = SocketRoutes::new(store_in(temp.path()), Arc::clone(&requests));
        Self {
            _temp: temp,
            routes,
            requests,
        }
    }

    /// The reply to `api` called with `arguments`, a JSON object.
    fn call(&self, api: &str, arguments: Value) -> EditorHostResponse {
        let line = json!({"api": api, "arguments": arguments}).to_string();
        decode_response(&self.routes.answer(&line, &AtomicBool::new(false))).unwrap()
    }

    fn run(&self, operation: &str, args: Value) -> EditorHostResponse {
        self.call(api::AGENTIC_RUN, json!({"operation": operation, "args": args}))
    }
}

fn value(response: &EditorHostResponse) -> Value {
    serde_json::to_value(response.value.as_ref().expect("a value")).unwrap()
}

#[test]
fn list_shows_every_launcher_route_and_no_other() {
    let fixture = Fixture::new();
    let response = fixture.call(api::AGENTIC_LIST, json!({}));
    assert!(response.is_success(), "{response:?}");
    let listed = value(&response);
    let mut names: Vec<_> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    let mut expected: Vec<_> = route_specs()
        .filter(|spec| spec.scope == acacia_scripting_tools::RouteScope::Launcher)
        .map(|spec| spec.api.to_owned())
        .collect();
    expected.sort();
    assert_eq!(names, expected);
    assert!(names.contains(&api::LAUNCHER_FOCUS.to_owned()));
    assert!(names.contains(&api::LAUNCHER_PROJECTS_LIST.to_owned()));
    assert_eq!(listed["total"], names.len());
    assert_eq!(
        listed["tools"][0]["scope"],
        json!(acacia_scripting_tools::RouteScope::Launcher)
    );
    assert_eq!(listed["registryFingerprint"], registry_fingerprint());
}

#[test]
fn list_narrows_by_operation_and_refuses_one_of_another_scope() {
    let fixture = Fixture::new();
    let one = value(&fixture.call(
        api::AGENTIC_LIST,
        json!({"operation": api::LAUNCHER_FOCUS, "schema": true}),
    ));
    assert_eq!(one["total"], 1);
    assert!(one["tools"][0]["inputSchema"].is_object());
    let other = fixture.call(api::AGENTIC_LIST, json!({"operation": api::PROJECT_CHECK}));
    assert!(other.error.unwrap().message.contains("wrong_scope"));
}

#[test]
fn run_answers_a_launcher_route_with_its_finished_job() {
    let fixture = Fixture::new();
    let response = fixture.run(api::LAUNCHER_PROJECTS_LIST, json!({}));
    assert!(response.is_success(), "{response:?}");
    let job = value(&response);
    assert_eq!(job["status"], "succeeded");
    assert_eq!(job["result"]["value"], json!([]));
    assert_eq!(fixture.requests.take(), LauncherRequests::default());
}

#[test]
fn run_reports_a_route_that_fails_as_a_failed_job() {
    let fixture = Fixture::new();
    let job = value(&fixture.run(
        api::LAUNCHER_PROJECTS_REGISTER,
        json!({"path": "/nonexistent/acacia-folder"}),
    ));
    assert_eq!(job["status"], "failed");
    assert_eq!(job["result"]["failed"], true);
}

#[test]
fn focus_asks_the_app_to_focus_and_rescan() {
    let fixture = Fixture::new();
    let job = value(&fixture.run(api::LAUNCHER_FOCUS, json!({})));
    assert_eq!(job["status"], "succeeded");
    assert_eq!(
        fixture.requests.take(),
        LauncherRequests {
            focus: true,
            rescan: true,
            open_files: Vec::new(),
        }
    );
    assert_eq!(fixture.requests.take(), LauncherRequests::default());

    let with_files = value(&fixture.run(
        api::LAUNCHER_FOCUS,
        json!({"openFiles": ["/tmp/alpha/alpha.acaprj", "/tmp/beta/beta.acaprj"]}),
    ));
    assert_eq!(with_files["status"], "succeeded");
    assert_eq!(
        fixture.requests.take(),
        LauncherRequests {
            focus: true,
            rescan: true,
            open_files: vec![
                PathBuf::from("/tmp/alpha/alpha.acaprj"),
                PathBuf::from("/tmp/beta/beta.acaprj"),
            ],
        }
    );
}

#[test]
fn a_route_that_changes_the_launcher_asks_for_a_rescan_without_focus() {
    let fixture = Fixture::new();
    let job = value(&fixture.run(api::LAUNCHER_SETTINGS_SET, json!({"graphicsBackend": "wgpu"})));
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(
        fixture.requests.take(),
        LauncherRequests {
            focus: false,
            rescan: true,
            open_files: Vec::new(),
        }
    );
}

#[test]
fn run_refuses_what_the_launcher_does_not_serve() {
    let fixture = Fixture::new();
    let other = fixture.run(api::PROJECT_CHECK, json!({}));
    assert!(other.error.unwrap().message.contains("wrong_scope"));
    let unknown = fixture.run("Acacia.Nothing", json!({}));
    assert!(unknown.error.unwrap().message.contains("missing_tool"));
    let batch = fixture.call(
        api::AGENTIC_RUN,
        json!({"batch": [{"operation": api::LAUNCHER_FOCUS, "args": {}}]}),
    );
    assert!(batch.error.unwrap().message.contains("one operation at a time"));
    let read_only = fixture.call(
        api::AGENTIC_RUN,
        json!({"operation": api::LAUNCHER_FOCUS, "args": {}, "readOnly": true}),
    );
    assert!(read_only.error.unwrap().message.contains("read_only"));
    let bad = fixture.run(api::LAUNCHER_SETTINGS_SET, json!({"graphicsBackend": 3}));
    assert!(bad.error.unwrap().message.contains("invalid_arguments"));
    assert_eq!(fixture.requests.take(), LauncherRequests::default());
}

#[test]
fn observe_finds_a_finished_job_and_only_that() {
    let fixture = Fixture::new();
    let job = value(&fixture.run(api::LAUNCHER_SETTINGS_GET, json!({})));
    let id = job["jobId"].as_str().unwrap();
    let page = value(&fixture.call(api::AGENTIC_OBSERVE, json!({"jobId": id})));
    assert_eq!(page["job"]["status"], "succeeded");
    assert_eq!(page["events"], json!([]));
    assert_eq!(page["gap"], false);
    let missing = fixture.call(api::AGENTIC_OBSERVE, json!({"jobId": "other:1"}));
    assert!(missing.error.unwrap().message.contains("missing_job"));
    let foreign = fixture.call(api::AGENTIC_OBSERVE, json!({"cursor": "other:0"}));
    assert!(foreign.error.unwrap().message.contains("session_changed"));
}

#[test]
fn the_socket_takes_only_the_verbs() {
    let fixture = Fixture::new();
    let plain = fixture.call(api::LAUNCHER_SETTINGS_GET, json!({}));
    assert!(plain.error.unwrap().message.contains("call a route through"));
    let bad = decode_response(&fixture.routes.answer("not json", &AtomicBool::new(false))).unwrap();
    assert!(bad.error.unwrap().message.contains("Invalid launcher request"));
}

#[test]
fn only_the_newest_jobs_are_kept() {
    let fixture = Fixture::new();
    let first = value(&fixture.run(api::LAUNCHER_SETTINGS_GET, json!({})))["jobId"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..KEPT_JOBS {
        fixture.run(api::LAUNCHER_SETTINGS_GET, json!({}));
    }
    let gone = fixture.call(api::AGENTIC_OBSERVE, json!({"jobId": first}));
    assert!(gone.error.unwrap().message.contains("missing_job"));
}

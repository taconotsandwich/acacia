use super::*;
use std::collections::BTreeSet;

const UNMARKED: [&str; 3] = [
    routes::api::EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE,
    routes::api::EDITOR_SESSION_UNDO_END_OPERATION_SCOPE,
    routes::api::PROJECT_PACKAGES_PUBLISH,
];

const CLIENT_ONLY: &str = "Fixture.Editor.Session.ClientOnly";

#[route("Fixture.Editor.Session.ClientOnly", scope = "session", agent = false)]
fn client_only() -> Result<Value, RouteError> {
    create("From a client".into())
}

fn listed(services: &Rc<EditorServices>, caller: &str) -> BTreeSet<String> {
    let response = invoke(services, "list", json!({"limit": MAX_LIST_LIMIT, "caller": caller}));
    assert!(response.is_success(), "{response:?}");
    let listed = serde_json::to_value(response.value).unwrap();
    assert_eq!(listed["nextOffset"], Value::Null, "one page lists every tool");
    listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

fn error_code(response: &EditorHostResponse) -> String {
    let value = serde_json::to_value(response.value.clone()).unwrap();
    value["error"]["code"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn an_agent_lists_every_tool_a_client_lists_but_the_unmarked_routes() {
    let services = fixture();
    let client = listed(&services, "client");
    let agent = listed(&services, "agent");
    let left_out: Vec<_> = client.difference(&agent).map(String::as_str).collect();
    assert_eq!(left_out, [UNMARKED[0], UNMARKED[1], UNMARKED[2], CLIENT_ONLY]);
    assert!(agent.is_subset(&client));
    for kept in [
        routes::api::EDITOR_SESSION_SNAPSHOT,
        routes::api::EDITOR_SESSION_JOBS_CANCEL,
        routes::api::PROJECT_JOBS_READ_ARTIFACT,
        routes::api::EDITOR_SESSION_STATUS,
        routes::api::EDITOR_SESSION_CLOSE,
        "Fixture.Editor.Session.Create",
    ] {
        assert!(agent.contains(kept), "{kept}");
    }
    services.shutdown_with_host();
}

#[test]
fn a_call_without_a_caller_lists_every_route() {
    let services = fixture();
    let default = invoke(&services, "list", json!({"limit": MAX_LIST_LIMIT}));
    let default = serde_json::to_value(default.value).unwrap();
    assert_eq!(default["total"], listed(&services, "client").len());
    services.shutdown_with_host();
}

#[test]
fn an_agent_describing_an_unmarked_route_finds_none() {
    let services = fixture();
    for operation in UNMARKED {
        let described = |caller: &str| {
            invoke(
                &services,
                "list",
                json!({"operation": operation, "schema": true, "caller": caller}),
            )
        };
        assert!(described("client").is_success(), "{operation}");
        let refused = described("agent");
        assert!(!refused.is_success(), "{operation}");
        assert_eq!(error_code(&refused), "missing_tool");
    }
    services.shutdown_with_host();
}

#[test]
fn an_agent_run_of_an_unmarked_route_is_refused_before_anything_runs() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    for operation in UNMARKED {
        let refused = invoke(
            &services,
            "run",
            json!({"operation": operation, "args": {"label": "scope", "id": 1}, "caller": "agent"}),
        );
        assert!(!refused.is_success(), "{operation}");
        assert_eq!(error_code(&refused), "not_for_agents", "{operation}");
    }
    let batch = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}},
            {"operation": UNMARKED[0], "args": {"label": "scope"}}
        ], "caller": "agent"}),
    );
    assert_eq!(error_code(&batch), "not_for_agents");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    services.shutdown_with_host();
}

#[test]
fn an_agent_runs_a_marked_route_and_a_client_runs_an_unmarked_one() {
    let services = fixture();
    for operation in [routes::api::EDITOR_SESSION_SNAPSHOT, routes::api::EDITOR_SESSION_STATUS] {
        let marked = invoke(&services, "run", json!({"operation": operation, "caller": "agent"}));
        assert!(marked.is_success(), "{operation}: {marked:?}");
    }
    let unmarked = invoke(&services, "run", json!({"operation": UNMARKED[1], "args": {"id": 1}}));
    assert_ne!(error_code(&unmarked), "not_for_agents", "{unmarked:?}");
    services.shutdown_with_host();
}

#[test]
fn a_script_route_without_the_agent_mark_is_only_for_clients() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let run = |caller: &str| invoke(&services, "run", json!({"operation": CLIENT_ONLY, "caller": caller}));
    assert!(!listed(&services, "agent").contains(CLIENT_ONLY));
    assert_eq!(error_code(&run("agent")), "not_for_agents");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);

    assert!(listed(&services, "client").contains(CLIENT_ONLY));
    let submitted = run("client");
    assert!(submitted.is_success(), "{submitted:?}");
    let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 1);
    services.shutdown_with_host();
}

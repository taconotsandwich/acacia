use super::*;
use acacia_editor_protocol::routes::api;

#[route("Fixture.Editor.Session.CallRoute", scope = "session")]
fn call_route(route: String) -> Result<Value, RouteError> {
    EditorContext::current()
        .and_then(|context| context.invoke(&route, json!({})))
        .map_err(|error| RouteError::new("host_failed", error.to_string()))
}

const RULE: &str = "atomic batch may call only session-scoped routes that are queries or that one undo takes back";

fn names(services: &Rc<EditorServices>) -> Vec<String> {
    services
        .session()
        .borrow()
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.name.clone())
        .collect()
}

fn run(services: &Rc<EditorServices>, arguments: Value) -> Value {
    let submitted = invoke(services, "run", arguments);
    assert!(submitted.is_success(), "{submitted:?}");
    finish(services, serde_json::to_value(submitted.value).unwrap())
}

fn create(name: &str) -> Value {
    json!({"operation":"Fixture.Editor.Session.Create","args":{"name":name}})
}

fn route_create(services: &Rc<EditorServices>, name: &str) -> String {
    let response = invoke(
        services,
        api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
        json!({"options":{"name":name,"dimension":"general"}}),
    );
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_successful_atomic_batch_lands_in_one_tick_as_one_undo_step() {
    let services = fixture();
    let before = names(&services);
    let submitted = invoke(
        &services,
        "run",
        json!({"batch":[create("First"),create("Second")],"atomic":true}),
    );
    // One pump ran both steps; a plain batch takes one tick for each.
    let after = names(&services);
    assert!(after.contains(&"First".to_owned()), "{after:?}");
    assert!(after.contains(&"Second".to_owned()), "{after:?}");
    let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["value"]["results"].as_array().unwrap().len(), 2);

    let undone = invoke(&services, api::EDITOR_SESSION_UNDO_UNDO, json!({}));
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(names(&services), before);
    services.shutdown_with_host();
}

#[test]
fn a_failing_step_takes_back_every_step_before_it() {
    let services = fixture();
    let before = names(&services);
    let job = run(
        &services,
        json!({
            "batch":[create("First"),{"operation":"Fixture.Editor.Session.Fail"},create("Never")],
            "atomic":true
        }),
    );
    assert_eq!(job["status"], "failed", "{job}");
    let error = &job["result"]["error"];
    assert_eq!(error["code"], "fixture_failure");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("Step 2"), "{message}");
    assert!(message.contains("rolled back"), "{message}");
    assert_eq!(names(&services), before);
    services.shutdown_with_host();
}

#[test]
fn every_kind_of_world_edit_rolls_back() {
    let services = fixture();
    let parent = route_create(&services, "Parent");
    let child = route_create(&services, "Child");
    let before = services.session().borrow().snapshot().nodes;
    let step = |operation: &str, args: Value| json!({"operation":operation,"args":args});
    let job = run(
        &services,
        json!({
            "batch":[
                step(api::EDITOR_SESSION_WORLD_NODES_RENAME, json!({"node":child,"name":"Renamed"})),
                step(api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED, json!({"node":child,"enabled":false})),
                step(api::EDITOR_SESSION_WORLD_NODES_REPARENT, json!({"node":child,"newParent":parent})),
                step(api::EDITOR_SESSION_WORLD_NODES_DUPLICATE, json!({"node":parent})),
                step(api::EDITOR_SESSION_WORLD_NODES_DELETE, json!({"node":child})),
                {"operation":"Fixture.Editor.Session.Fail"}
            ],
            "atomic":true
        }),
    );
    // Reaching the last step proves each edit took effect before it was undone.
    assert_eq!(job["result"]["error"]["code"], "fixture_failure", "{job}");
    assert_eq!(services.session().borrow().snapshot().nodes, before);
    services.shutdown_with_host();
}

#[test]
fn a_tool_that_awaits_fails_the_batch_and_never_continues() {
    let services = fixture();
    let before = names(&services);
    let job = run(
        &services,
        json!({
            "batch":[
                create("First"),
                {"operation":"Fixture.Editor.Session.Async","args":{"name":"Awaited"}}
            ],
            "atomic":true
        }),
    );
    assert_eq!(job["result"]["error"]["code"], "not_atomic", "{job}");
    for _ in 0..8 {
        invoke(&services, "list", json!({"limit":1}));
    }
    assert_eq!(names(&services), before);
    services.shutdown_with_host();
}

#[test]
fn operations_outside_the_atomic_rule_are_refused_before_anything_runs() {
    let services = fixture();
    let before = names(&services);
    for (operation, args) in [
        (api::EDITOR_SESSION_SELECTION_CLEAR, json!({})),
        (api::PROJECT_BUILD, json!({})),
        (api::EDITOR_SESSION_UNDO_UNDO, json!({})),
        (api::LAUNCHER_PROJECTS_LIST, json!({})),
        (api::EDITOR_SESSION_JOBS_CANCEL, json!({"jobId":"any"})),
        (api::EDITOR_SESSION_CLOSE, json!({})),
        (api::PROJECT_JOBS_READ_ARTIFACT, json!({"artifact":"any"})),
    ] {
        let submitted = invoke(
            &services,
            "run",
            json!({"batch":[create("Never"),{"operation":operation,"args":args}],"atomic":true}),
        );
        assert!(!submitted.is_success(), "{operation}");
        let value = serde_json::to_value(submitted.value).unwrap();
        assert_eq!(value["error"]["code"], "not_atomic", "{operation}");
        assert_eq!(value["error"]["message"], format!("{operation} is refused: an {RULE}"));
    }
    assert_eq!(names(&services), before);
    services.shutdown_with_host();
}

#[test]
fn a_tool_calling_a_route_outside_the_atomic_rule_fails_the_batch() {
    let services = fixture();
    let before = names(&services);
    for route in [api::EDITOR_SESSION_CONSOLE_CLEAR, api::LAUNCHER_PROJECTS_LIST] {
        let job = run(
            &services,
            json!({
                "batch":[create("First"),{"operation":"Fixture.Editor.Session.CallRoute","args":{"route":route}}],
                "atomic":true
            }),
        );
        assert_eq!(job["status"], "failed", "{job}");
        let message = job["result"]["error"]["message"].as_str().unwrap();
        assert!(message.contains(&format!("{route} is refused: an {RULE}")), "{message}");
        assert_eq!(names(&services), before);
    }
    services.shutdown_with_host();
}

#[test]
fn an_atomic_batch_runs_session_queries_directly_and_from_a_tool() {
    let services = fixture();
    for (query, name) in [
        (api::EDITOR_SESSION_CONSOLE_GET_ENTRIES, "First"),
        (api::EDITOR_SESSION_STATUS, "Second"),
    ] {
        let job = run(
            &services,
            json!({
                "batch":[
                    create(name),
                    {"operation":query},
                    {"operation":"Fixture.Editor.Session.CallRoute","args":{"route":query}}
                ],
                "atomic":true
            }),
        );
        assert_eq!(job["status"], "succeeded", "{query}: {job}");
        assert_eq!(
            job["result"]["value"]["results"].as_array().unwrap().len(),
            3,
            "{query}"
        );
        assert!(names(&services).contains(&name.to_owned()), "{query}");
    }
    services.shutdown_with_host();
}

#[test]
fn the_run_tool_describes_atomic_with_the_rule_its_refusals_give() {
    let [_, run, _] = editor_tool_definitions();
    let description = run.schema["properties"]["atomic"]["description"].as_str().unwrap();
    assert!(description.contains(RULE), "{description}");
}

#[test]
fn an_old_revision_is_a_conflict_and_the_current_one_runs() {
    let services = fixture();
    // Events are sampled as a request is delivered.
    invoke(&services, "list", json!({"limit":1}));
    let page = invoke(&services, "observe", json!({"topic":"world.changed"}));
    let page = serde_json::to_value(page.value).unwrap();
    let revision = page["events"].as_array().unwrap().last().unwrap()["data"]["revision"]
        .as_u64()
        .unwrap();

    let before = names(&services);
    for atomic in [true, false] {
        let job = run(
            &services,
            json!({
                "batch":[create("Never")],
                "atomic":atomic,
                "expectRevision":revision + 1
            }),
        );
        assert_eq!(job["status"], "failed", "{job}");
        assert!(job.to_string().contains("conflict"), "{job}");
    }
    assert_eq!(names(&services), before);

    let job = run(
        &services,
        json!({"batch":[create("Current")],"atomic":true,"expectRevision":revision}),
    );
    assert_eq!(job["status"], "succeeded", "{job}");
    services.shutdown_with_host();
}

#[test]
fn an_open_undo_scope_refuses_an_atomic_batch() {
    let services = fixture();
    let before = names(&services);
    let scope = services.session().borrow_mut().begin_operation_scope("Held open");
    let job = run(&services, json!({"batch":[create("Never")],"atomic":true}));
    assert_eq!(job["result"]["error"]["code"], "not_atomic", "{job}");
    assert_eq!(names(&services), before);
    services.session().borrow_mut().end_operation_scope(scope);
    services.shutdown_with_host();
}

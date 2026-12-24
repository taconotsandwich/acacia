use super::*;
use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_protocol::EditorHostValue;
use acacia_editor_rs::{
    EditorContext, LinkedEditorSession, LinkedEditors,
    routes::{RouteError, route},
};
use std::rc::Rc;

mod abandoning;
mod adopting;
#[cfg(feature = "acacia-agent")]
mod agent;
mod artifacts;
mod atomic;
pub(crate) mod baking;
mod following;
mod importing;
mod job_records;
mod off_thread;
mod offscreen;
mod sampling;
mod scopes;
mod working;
pub(super) use abandoning::Stubbed;

#[route(
    "Fixture.Editor.Session.Create",
    scope = "session",
    description = "Create through the owning authoring session"
)]
fn create(name: String) -> Result<Value, RouteError> {
    EditorContext::current()
        .and_then(|context| {
            context.invoke(
                routes::api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
                json!({"options":{"name":name,"dimension":"general"}}),
            )
        })
        .map_err(|error| RouteError::new("host_failed", error.to_string()))
}

/// Start a build as editor code does while a run's step calls it, and return the
/// route's reply.
#[route("Fixture.Editor.Session.Build", scope = "session")]
fn build() -> Result<Value, RouteError> {
    EditorContext::current()
        .and_then(|context| context.invoke(routes::api::PROJECT_BUILD, json!({"target":"web"})))
        .map_err(|error| RouteError::new("host_failed", error.to_string()))
}

#[route("Fixture.Editor.Session.Fail", scope = "session")]
fn fail() -> Result<(), RouteError> {
    Err(RouteError::new("fixture_failure", "Stop here"))
}

fn fixture() -> Rc<EditorServices> {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    fixture_with(state)
}

fn fixture_with(state: EditorState) -> Rc<EditorServices> {
    crate::initialize_editor_registry();
    let linked = Rc::new(LinkedEditorSession::default());
    let services = Rc::new(
        EditorServices::headless(EditorSession::from_state(state))
            .unwrap()
            .with_linked_editors(linked.clone()),
    );
    let plugins = ["acacia_editor_host".to_string()].into_iter().collect();
    let document = serde_json::from_value(linked.declarations(&plugins).unwrap()).unwrap();
    let mut loaded =
        crate::managed_editor::LoadedEditorDeclarations::from_provider(document, ExtensionProvider::Linked);
    loaded.linked_plugins = plugins;
    let _scope = services.extension_scope();
    services.install_extensions(loaded).unwrap();
    drop(_scope);
    services
}

fn invoke(services: &Rc<EditorServices>, api: &str, arguments: Value) -> EditorHostResponse {
    let _scope = services.extension_scope();
    let response = services.dispatch(
        &acacia_editor::host::EditorHost,
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &acacia_editor_protocol::agentic::request(api, arguments).unwrap(),
    );
    jobs::pump(
        services,
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
    );
    services.deliver_editor_events();
    response
}

#[test]
fn typed_tools_mutate_the_owning_session_and_batches_stop_without_rollback() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let response = invoke(
        &services,
        "list",
        json!({"operation":"Fixture.Editor.Session.Create","schema":true}),
    );
    assert!(response.is_success(), "{response:?}");
    let listed = serde_json::to_value(response.value).unwrap();
    assert_eq!(
        listed["tools"][0]["inputSchema"]["properties"]["name"]["type"],
        "string"
    );
    let response = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"First"}},
            {"operation":"Fixture.Editor.Session.Fail"},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ]}),
    );
    assert!(response.is_success());
    let job = finish(&services, serde_json::to_value(response.value).unwrap());
    assert_eq!(job["status"], "failed");
    let result = &job["result"];
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
    assert_eq!(result["results"][1]["error"]["code"], "fixture_failure");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before + 1);
    assert!(services.session().borrow().snapshot().is_world_dirty);
    let response = invoke(&services, "observe", json!({"topic":"operation.completed"}));
    assert_eq!(
        serde_json::to_value(response.value).unwrap()["events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    services.shutdown_with_host();
    assert!(
        list(
            &services,
            ListArguments {
                operation: Some("Fixture.Editor.Session.Create".into()),
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn list_gives_the_scope_of_every_route_and_extension_tool() {
    let services = fixture();
    let window_route = routes::api::EDITOR_WINDOW_APPLICATION_REPAINT_ALL;
    for (headless, schema) in [(false, false), (false, true), (true, false), (true, true)] {
        services.agentic_board.set_headless(headless);
        let listed = |operation: &str| {
            let response = invoke(&services, "list", json!({"operation":operation,"schema":schema}));
            assert!(response.is_success(), "{operation}: {response:?}");
            let listed = serde_json::to_value(response.value).unwrap();
            assert_eq!(listed["tools"][0]["name"], operation);
            assert_eq!(listed["tools"][0]["inputSchema"].is_object(), schema);
            listed["tools"][0]["scope"].clone()
        };
        for (operation, scope) in [
            (routes::api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE, "session"),
            (routes::api::PROJECT_BUILD, "project"),
            (routes::api::EDITOR_SESSION_JOBS_CANCEL, "session"),
            (routes::api::PROJECT_JOBS_READ_ARTIFACT, "project"),
            (routes::api::EDITOR_SESSION_STATUS, "session"),
            (routes::api::EDITOR_SESSION_CLOSE, "session"),
            ("Fixture.Editor.Session.Create", "session"),
        ] {
            assert_eq!(listed(operation), scope, "{operation}, headless {headless}");
        }
        if !headless {
            assert_eq!(listed(window_route), "window");
        }
    }
    services.shutdown_with_host();
}

#[test]
fn an_editor_leaves_the_launcher_routes_to_the_command_line() {
    let services = fixture();
    for tool in ["list", "run"] {
        let refused = invoke(
            &services,
            tool,
            json!({"operation":routes::api::LAUNCHER_PROJECTS_LIST}),
        );
        assert!(!refused.is_success(), "{tool}: {refused:?}");
        let value = serde_json::to_value(refused.value).unwrap();
        assert_eq!(value["error"]["code"], "wrong_scope", "{tool}: {value}");
    }
    let listed = invoke(&services, "list", json!({"query":"Acacia.Launcher"}));
    let listed = serde_json::to_value(listed.value).unwrap();
    assert!(
        listed["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tool| tool["scope"] != "launcher"),
        "{listed}"
    );
    services.shutdown_with_host();
}

#[test]
fn headless_discovery_omits_window_routes_and_rejects_them() {
    let services = fixture();
    for tool in ["list", "run"] {
        let refused = invoke(
            &services,
            tool,
            json!({"operation":routes::api::EDITOR_WINDOW_DOCK_SELECT_PANEL}),
        );
        assert!(!refused.is_success(), "{tool}: {refused:?}");
        let value = serde_json::to_value(refused.value).unwrap();
        assert_eq!(value["error"]["code"], "wrong_scope", "{tool}: {value}");
    }
    services.shutdown_with_host();
}

#[test]
fn socket_edits_share_unsaved_live_state_and_keep_headless_state_separate() {
    use crate::session_thread::SessionThread;
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
    };
    fn exchange(stream: &mut UnixStream, request: EditorHostRequest) -> EditorHostResponse {
        writeln!(stream, "{}", acacia_editor_protocol::encode_request(&request).unwrap()).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        acacia_editor_protocol::decode_response(&line).unwrap()
    }
    fn start(headless: bool) -> SessionThread {
        crate::initialize_editor_registry();
        SessionThread::spawn_services(move || {
            let mut state = EditorState::default();
            state.new_world("assets/worlds/main.acacia");
            let services = EditorServices::headless(EditorSession::from_state(state))?;
            services.agentic_board.set_headless(headless);
            Ok(services)
        })
        .unwrap()
    }
    let temp = tempfile::tempdir().unwrap();
    let live = start(false);
    let headless = start(true);
    let live_handle = live.handle();
    let other_handle = headless.handle();
    let path = temp.path().join("live.sock");
    let control = live_handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    // An edit made by the owner, before connecting a remote operation, is unsaved.
    assert!(
        live_handle
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    let before = live_handle.read().snapshot.nodes.len();
    let other_before = other_handle.read().snapshot.nodes.len();
    let status = json!({"operation":routes::api::EDITOR_SESSION_STATUS});
    let status = exchange(
        &mut stream,
        acacia_editor_protocol::agentic::request("run", status).unwrap(),
    );
    let identity = serde_json::to_value(status.value).unwrap()["result"]["value"].clone();
    assert_eq!(identity["mode"], "live");
    let mut request = acacia_editor_protocol::agentic::request("run", json!({"operation":routes::api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,"args":{"options":{"name":"Remote unsaved","dimension":"general"}}})).unwrap();
    request.target = Some(SessionTarget {
        session: identity["session"].as_str().unwrap().into(),
        project: None,
    });
    let submitted = exchange(&mut stream, request.clone());
    assert!(submitted.is_success());
    let id = serde_json::to_value(submitted.value).unwrap()["jobId"].clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let response = exchange(
            &mut stream,
            acacia_editor_protocol::agentic::request("observe", json!({"jobId":id})).unwrap(),
        );
        let job = serde_json::to_value(response.value).unwrap()["job"].clone();
        if job["status"] == "succeeded" {
            break;
        }
        assert!(matches!(job["status"].as_str(), Some("queued" | "running")), "{job}");
        assert!(std::time::Instant::now() < deadline, "{job}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(live_handle.read().snapshot.nodes.len(), before + 1);
    assert!(live_handle.read().snapshot.is_world_dirty);
    assert_eq!(other_handle.read().snapshot.nodes.len(), other_before);
    request.target.as_mut().unwrap().session = "replaced-session".into();
    assert!(!exchange(&mut stream, request).is_success());
    assert_eq!(live_handle.read().snapshot.nodes.len(), before + 1);
    drop(stream);
    drop(control);
    assert!(!path.exists());
    live.stop().unwrap();
    headless.stop().unwrap();
}

#[test]
fn headed_and_headless_sockets_reject_plain_routes_and_name_run() {
    use crate::session_thread::SessionThread;
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
    };
    fn exchange(stream: &mut UnixStream, request: EditorHostRequest) -> EditorHostResponse {
        writeln!(stream, "{}", acacia_editor_protocol::encode_request(&request).unwrap()).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        acacia_editor_protocol::decode_response(&line).unwrap()
    }
    let temp = tempfile::tempdir().unwrap();
    for (label, headless) in [("headed", false), ("headless", true)] {
        crate::initialize_editor_registry();
        let owner = SessionThread::spawn_services(move || {
            let mut state = EditorState::default();
            state.new_world("assets/worlds/main.acacia");
            let services = EditorServices::headless(EditorSession::from_state(state))?;
            services.agentic_board.set_headless(headless);
            Ok(services)
        })
        .unwrap();
        let handle = owner.handle();
        let path = temp.path().join(format!("{label}.sock"));
        let control = handle.start_control(path.clone()).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let before = handle.read().snapshot.nodes.len();
        for request in [
            EditorHostRequest::new(routes::api::EDITOR_SESSION_SNAPSHOT),
            EditorHostRequest::new(routes::api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE).with_argument(
                "options",
                EditorHostValue::from_json(json!({ "name": "Rejected", "dimension": "general" })),
            ),
        ] {
            let response = exchange(&mut stream, request);
            assert!(!response.is_success(), "{label}: {response:?}");
            let error = response.error.expect("plain route must return an error");
            assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{label}: {error:?}");
            assert!(
                error.message.contains(routes::api::AGENTIC_RUN),
                "{label}: {}",
                error.message
            );
            assert!(error.message.contains("run"), "{label}: {}", error.message);
        }
        assert_eq!(handle.read().snapshot.nodes.len(), before, "{label}");
        drop(stream);
        drop(control);
        owner.stop().unwrap();
    }
}

fn finish(services: &Rc<EditorServices>, submitted: Value) -> Value {
    let id = submitted["jobId"].as_str().unwrap();
    for _ in 0..20 {
        let response = invoke(services, "observe", json!({"jobId":id}));
        assert!(response.is_success(), "{response:?}");
        let job = serde_json::to_value(response.value).unwrap()["job"].clone();
        if matches!(job["status"].as_str(), Some("succeeded" | "failed" | "cancelled")) {
            return job;
        }
    }
    panic!("Invocation never settled");
}

#[route("Fixture.Editor.Session.Async", scope = "session")]
async fn async_create(name: String) -> Result<Value, RouteError> {
    let mut remaining = 3;
    std::future::poll_fn(|cx| {
        if remaining == 0 {
            return std::task::Poll::Ready(());
        }
        remaining -= 1;
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    })
    .await;
    create(name)
}

#[test]
fn a_batch_with_a_badly_typed_step_is_refused_before_any_step_runs() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let submitted = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}},
            {"operation":routes::api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED,"args":{"node":"id","enabled":"yes"}}
        ]}),
    );
    assert!(!submitted.is_success(), "{submitted:?}");
    let value = serde_json::to_value(submitted.value).unwrap();
    assert_eq!(value["error"]["code"], "invalid_arguments", "{value}");
    assert!(value["error"]["message"].as_str().unwrap().contains("'enabled'"));
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    services.shutdown_with_host();
}

#[test]
fn a_read_only_invocation_runs_queries_and_refuses_everything_else() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let snapshot = routes::api::EDITOR_SESSION_SNAPSHOT;
    for arguments in [
        json!({"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"},"readOnly":true}),
        json!({"operation":routes::api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,"args":{"options":{"name":"Never"}},"readOnly":true}),
        json!({"operation":routes::api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":"any"},"readOnly":true}),
        json!({"operation":routes::api::EDITOR_SESSION_CLOSE,"readOnly":true}),
        json!({"batch":[
            {"operation":snapshot},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ],"readOnly":true}),
    ] {
        let refused = invoke(&services, "run", arguments.clone());
        assert!(!refused.is_success(), "{arguments}");
        let value = serde_json::to_value(refused.value).unwrap();
        assert_eq!(value["error"]["code"], "read_only", "{arguments}");
    }
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    for arguments in [
        json!({"operation":snapshot,"readOnly":true}),
        json!({"operation":"Acacia.Editor.Session.Status","readOnly":true}),
    ] {
        let allowed = invoke(&services, "run", arguments.clone());
        assert!(allowed.is_success(), "{arguments}: {allowed:?}");
    }
    assert!(!services.agentic_stopping(), "a refused close closes nothing");
    services.shutdown_with_host();
}

#[test]
fn runtime_state_is_published_as_it_changes() {
    let services = fixture();
    let states = |services: &Rc<EditorServices>| -> Vec<Value> {
        let page = invoke(services, "observe", json!({"topic":"runtime.changed"}));
        serde_json::to_value(page.value).unwrap()["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["data"].clone())
            .collect()
    };
    invoke(&services, "list", json!({"limit":1}));
    assert_eq!(states(&services), [json!({"play":"Stopped","scripts":"Idle"})]);
    services
        .session()
        .borrow_mut()
        .set_script_reload_state(acacia_editor::session::ScriptReloadState::Building);
    invoke(&services, "list", json!({"limit":1}));
    assert_eq!(
        states(&services),
        [
            json!({"play":"Stopped","scripts":"Idle"}),
            json!({"play":"Stopped","scripts":"Building"})
        ]
    );
    services.shutdown_with_host();
}

#[test]
fn a_selection_is_told_once_the_next_route_ends() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    let services = fixture_with(state);
    let last_told = |services: &Rc<EditorServices>| -> Value {
        let page = invoke(services, "observe", json!({"topic":"selection.changed"}));
        let events = serde_json::to_value(page.value).unwrap()["events"].clone();
        events.as_array().unwrap().last().unwrap()["data"]["nodes"].clone()
    };
    let node = services.session().borrow().snapshot().nodes.last().unwrap().id.clone();

    services.session().borrow_mut().select_nodes(&[]);
    invoke(&services, "list", json!({"limit":1}));
    assert_eq!(last_told(&services), json!([]));

    services
        .session()
        .borrow_mut()
        .select_nodes(std::slice::from_ref(&node));
    invoke(&services, "list", json!({"limit":1}));
    assert_eq!(last_told(&services), json!([node]));
    services.shutdown_with_host();
}

/// Holds the session thread for 150 ms of the clock the test drives.
#[route("Fixture.Editor.Session.Slow", scope = "session")]
fn slow() {
    super::board::TEST_CLOCK.set(
        super::board::TEST_CLOCK
            .get()
            .map(|now| now + std::time::Duration::from_millis(150)),
    );
}

#[test]
fn a_step_that_holds_the_session_thread_is_reported_by_name() {
    // Only the slow step moves the clock, so the quick one takes no time however
    // loaded the machine is.
    super::board::TEST_CLOCK.set(Some(std::time::Instant::now()));
    let services = fixture();
    let slow_events = |services: &Rc<EditorServices>| -> Value {
        let page = invoke(services, "observe", json!({"topic":"operation.slow"}));
        serde_json::to_value(page.value).unwrap()["events"].clone()
    };
    let quick = invoke(
        &services,
        "run",
        json!({"operation":"Fixture.Editor.Session.Create","args":{"name":"Quick"}}),
    );
    finish(&services, serde_json::to_value(quick.value).unwrap());
    assert_eq!(slow_events(&services), json!([]));

    let slow = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Slow"}));
    let job = finish(&services, serde_json::to_value(slow.value).unwrap());
    let events = slow_events(&services);
    assert_eq!(events.as_array().unwrap().len(), 1, "{events}");
    let event = &events[0]["data"];
    assert_eq!(event["operation"], "Fixture.Editor.Session.Slow");
    assert_eq!(event["jobId"], job["jobId"]);
    assert!(event["elapsedMs"].as_u64().unwrap() >= 100, "{event}");
    services.shutdown_with_host();
}

#[route("Fixture.Editor.Session.Pending", scope = "session")]
async fn pending() {
    std::future::pending::<()>().await;
}

#[test]
fn yielding_batch_can_be_observed_then_completes_in_order_and_retains_results() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let submitted = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Async","args":{"name":"Awaited"}},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Next"}},
            {"operation":"Fixture.Editor.Session.Fail"},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ]}),
    );
    let submitted = serde_json::to_value(submitted.value).unwrap();
    assert_eq!(submitted["status"], "queued");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    assert!(invoke(&services, "list", json!({"query":"fixture"})).is_success());
    let completed = finish(&services, submitted.clone());
    assert_eq!(completed["status"], "failed");
    assert_eq!(completed["result"]["results"].as_array().unwrap().len(), 3);
    let snapshot = services.session().borrow().snapshot();
    assert_eq!(snapshot.nodes.len(), before + 2);
    let again = finish(&services, submitted);
    assert_eq!(again, completed);
    services.shutdown_with_host();
}

#[test]
fn cancellation_and_reload_stop_pending_work_without_applying_later_batch_steps() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let submitted = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Pending"},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ]}),
    );
    let submitted = serde_json::to_value(submitted.value).unwrap();
    let cancel = invoke(
        &services,
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":submitted["jobId"]}}),
    );
    let cancelled = finish(&services, submitted);
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    assert_eq!(
        finish(&services, serde_json::to_value(cancel.value).unwrap())["status"],
        "cancelled",
        "cancelling answers with the job it cancelled"
    );
    let pending = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"}));
    assert!(services.reload_extensions(None).unwrap().is_none());
    assert_eq!(
        finish(&services, serde_json::to_value(pending.value).unwrap())["status"],
        "cancelled"
    );
    services.shutdown_with_host();
}

#[test]
fn full_pending_queue_still_accepts_cancellation_and_retained_history_is_bounded() {
    let services = fixture();
    let mut ids = Vec::new();
    for _ in 0..64 {
        let response = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"}));
        assert!(response.is_success());
        ids.push(serde_json::to_value(response.value).unwrap()["jobId"].clone());
    }
    assert!(!invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"})).is_success());
    let cancelled = invoke(
        &services,
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":ids[0]}}),
    );
    assert!(cancelled.is_success());
    finish(&services, serde_json::to_value(cancelled.value).unwrap());
    assert_eq!(finish(&services, json!({"jobId":ids[0]}))["status"], "cancelled");
    services.agentic_jobs.borrow_mut().cancel_all();
    invoke(&services, "list", json!({}));
    for _ in 0..130 {
        let response = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Fail"}));
        finish(&services, serde_json::to_value(response.value).unwrap());
    }
    assert!(!invoke(&services, "observe", json!({"jobId":ids[0]})).is_success());
    assert_eq!(services.session().borrow().run_jobs().len(), 128);
    services.shutdown_with_host();
}

#[route("Fixture.Editor.Session.Cleanup", scope = "session")]
async fn cleanup() {
    struct EditOnDrop;
    impl Drop for EditOnDrop {
        fn drop(&mut self) {
            let error = create("Stale cleanup".into()).unwrap_err();
            assert!(error.message.contains("project changed"), "{error}");
        }
    }
    let _edit = EditOnDrop;
    std::future::pending::<()>().await;
}

#[test]
fn a_retiring_invocation_cannot_edit_a_replacement_project() {
    crate::initialize_editor_registry();
    let services = fixture();
    let submitted = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Cleanup"}));
    let mut state = EditorState::default();
    state.set_project("replacement", "/replacement", "ready");
    state.new_world("assets/worlds/replacement.acacia");
    *services.session().borrow_mut() = EditorSession::from_state(state);
    let before = services.session().borrow().snapshot().nodes.len();
    let result = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(result["status"], "cancelled");
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    services.shutdown_with_host();
}

#[test]
fn async_work_advances_without_frames_or_an_outstanding_client_request() {
    let owner = crate::session_thread::SessionThread::spawn_services(|| {
        Rc::try_unwrap(fixture()).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap();
    let handle = owner.handle();
    let response = handle.dispatch(
        acacia_editor_protocol::agentic::request(
            "run",
            json!({
                "operation":"Fixture.Editor.Session.Async","args":{"name":"Detached async"}}
            ),
        )
        .unwrap(),
    );
    assert!(response.is_success());
    let id = serde_json::to_value(response.value).unwrap()["jobId"].clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    // Snapshot reads do not dispatch messages or drive the owner loop.
    while !handle
        .read()
        .snapshot
        .nodes
        .iter()
        .any(|node| node.name == "Detached async")
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The job is posted just after the step that made the node.
    loop {
        let response =
            handle.dispatch(acacia_editor_protocol::agentic::request("observe", json!({"jobId":id})).unwrap());
        let job = serde_json::to_value(response.value).unwrap()["job"].clone();
        if job["status"] == "succeeded" {
            break;
        }
        assert_eq!(job["status"], "running", "{job}");
        assert!(std::time::Instant::now() < deadline, "{job}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    owner.stop().unwrap();
}

#[test]
fn list_returns_the_registry_fingerprint() {
    let services = fixture();
    let expected = routes::registry_fingerprint();
    for args in [
        json!({}),
        json!({"limit": 1}),
        json!({"operation": "Fixture.Editor.Session.Create", "schema": true}),
    ] {
        let response = invoke(&services, "list", args.clone());
        assert!(response.is_success(), "{args}: {response:?}");
        let listed = serde_json::to_value(response.value).unwrap();
        assert_eq!(
            listed["registryFingerprint"].as_str(),
            Some(expected.as_str()),
            "{args}"
        );
    }
    services.shutdown_with_host();
}

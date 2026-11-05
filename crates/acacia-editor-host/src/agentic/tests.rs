use super::*;
use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_rs::{
    agentic::{agentic_tool, AgenticError},
    EditorContext, LinkedEditorSession, LinkedEditors,
};
use std::rc::Rc;

#[agentic_tool(
    "fixture.agentic.create",
    description = "Create through the owning authoring session"
)]
fn create(name: String) -> Result<Value, AgenticError> {
    EditorContext::current()
        .and_then(|context| {
            context.invoke(
                routes::api::WORLD_WORLD_NODES_CREATE_NODE,
                json!({"options":{"name":name,"dimension":"general"}}),
            )
        })
        .map_err(|error| AgenticError::new("host_failed", error))
}

#[agentic_tool("fixture.agentic.fail")]
fn fail() -> Result<(), AgenticError> {
    Err(AgenticError::new("fixture_failure", "Stop here"))
}

fn fixture() -> Rc<EditorServices> {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let linked = Rc::new(LinkedEditorSession::default());
    let services = Rc::new(
        EditorServices::headless(EditorSession::from_state(state))
            .unwrap()
            .with_linked_editors(linked.clone()),
    );
    let plugins = ["acacia_editor_host".to_string()].into_iter().collect();
    let document = serde_json::from_value(linked.declarations(&plugins).unwrap()).unwrap();
    let mut loaded = crate::managed_editor::LoadedEditorDeclarations::from_provider(
        document,
        ExtensionProvider::Linked,
    );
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
    services.deliver_editor_events();
    response
}

#[test]
fn typed_tools_mutate_the_owning_session_and_batches_stop_without_rollback() {
    let services = fixture();
    let before = services.session().borrow().snapshot().nodes.len();
    let response = invoke(
        &services,
        "agentic.list",
        json!({"operation":"fixture.agentic.create","schema":true}),
    );
    assert!(response.is_success(), "{response:?}");
    let listed = serde_json::to_value(response.value).unwrap();
    assert_eq!(
        listed["tools"][0]["inputSchema"]["properties"]["name"]["type"],
        "string"
    );
    let response = invoke(
        &services,
        "agentic.run",
        json!({"batch":[
            {"operation":"fixture.agentic.create","args":{"name":"First"}},
            {"operation":"fixture.agentic.fail"},
            {"operation":"fixture.agentic.create","args":{"name":"Never"}}
        ]}),
    );
    assert!(!response.is_success());
    let result = serde_json::to_value(response.value).unwrap();
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
    assert_eq!(result["results"][1]["error"]["code"], "fixture_failure");
    assert_eq!(
        services.session().borrow().snapshot().nodes.len(),
        before + 1
    );
    assert!(services.session().borrow().snapshot().is_world_dirty);
    let response = invoke(
        &services,
        "agentic.observe",
        json!({"topic":"operation.completed"}),
    );
    assert_eq!(
        serde_json::to_value(response.value).unwrap()["events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    services.shutdown_with_host();
    assert!(list(
        &services,
        ListArguments {
            operation: Some("fixture.agentic.create".into()),
            ..Default::default()
        }
    )
    .is_err());
}

#[test]
fn headless_discovery_omits_window_routes_and_rejects_them() {
    let services = fixture();
    assert!(!invoke(
        &services,
        "agentic.list",
        json!({"operation":routes::api::VIEWPORT_RENDER_FRAME})
    )
    .is_success());
    assert!(!invoke(
        &services,
        "agentic.run",
        json!({"operation":routes::api::VIEWPORT_RENDER_FRAME})
    )
    .is_success());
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
        writeln!(
            stream,
            "{}",
            acacia_editor_protocol::encode_request(&request).unwrap()
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        acacia_editor_protocol::decode_response(&line).unwrap()
    }
    fn start(headless: bool) -> SessionThread {
        SessionThread::spawn_services(move || {
            let mut state = EditorState::default();
            state.new_world("assets/worlds/main.acacia");
            let mut services = EditorServices::headless(EditorSession::from_state(state))?;
            services.headless = headless;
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
    assert!(live_handle
        .command(|session| session.create_node())
        .unwrap()
        .is_success());
    let before = live_handle.read().snapshot.nodes.len();
    let other_before = other_handle.read().snapshot.nodes.len();
    let identity = exchange(&mut stream, EditorHostRequest::new("agentic.session"));
    let identity = serde_json::to_value(identity.value).unwrap();
    let mut request = acacia_editor_protocol::agentic::request("agentic.run", json!({"operation":routes::api::WORLD_WORLD_NODES_CREATE_NODE,"args":{"options":{"name":"Remote unsaved","dimension":"general"}}})).unwrap();
    request.target = Some(SessionTarget {
        session: identity["session"].as_str().unwrap().into(),
        mode: "headless".into(),
        project: None,
    });
    assert!(!exchange(&mut stream, request.clone()).is_success());
    assert_eq!(live_handle.read().snapshot.nodes.len(), before);
    request.target.as_mut().unwrap().mode = "live".into();
    assert!(exchange(&mut stream, request.clone()).is_success());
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

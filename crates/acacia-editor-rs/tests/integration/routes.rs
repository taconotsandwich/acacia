use acacia_editor_rs::{
    EditorContext, EditorPluginSession,
    routes::{RouteError, RouteSchema, route},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Deserialize, Serialize, RouteSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    display_name: String,
    count: u32,
}

#[route(
    "Fixture.Editor.Session.Echo",
    scope = "session",
    description = "Return a typed item",
    kind = "query"
)]
fn echo(item: Item) -> Item {
    item
}

#[route("Fixture.Project.Fail", scope = "project", agent = false)]
fn fail() -> Result<(), RouteError> {
    Err(RouteError::new("fixture_failure", "Expected failure"))
}

#[route("Fixture.Editor.Session.Host", scope = "session", kind = "query")]
fn host(name: String) -> Result<serde_json::Value, RouteError> {
    EditorContext::current()
        .map_err(|e| RouteError::new("context", e.to_string()))?
        .invoke("fixture.read", json!({"name": name}))
        .map_err(|e| RouteError::new("host", e.to_string()))
}

#[test]
fn declared_routes_are_listed_decoded_run_and_retired() {
    let session = EditorPluginSession::new(|api, args| {
        assert_eq!(api, "fixture.read");
        Ok(args)
    });
    let routes = session.call("routeList", &serde_json::Value::Null).unwrap();
    let described = |name: &str| {
        let mut routes = routes.as_array().unwrap().iter();
        routes.find(|route| route["name"] == name).unwrap()
    };
    let echo = described("Fixture.Editor.Session.Echo");
    assert_eq!(echo["description"], "Return a typed item");
    assert_eq!(echo["scope"], "session");
    assert_eq!(echo["kind"], "query");
    assert_eq!(echo["agent"], true);
    let fail = described("Fixture.Project.Fail");
    assert_eq!(fail["description"], "");
    assert_eq!(fail["scope"], "project");
    assert_eq!(fail["kind"], "mutation");
    assert_eq!(fail["agent"], false);
    assert_eq!(echo["inputSchema"]["additionalProperties"], false);
    assert!(
        echo["inputSchema"]["$defs"]["Item"]["properties"]
            .get("displayName")
            .is_some()
    );
    let args = json!({"operation":"Fixture.Editor.Session.Echo","args":{"item":{"displayName":"x","count":3}}});
    assert_eq!(run(&session, args.clone())["value"], args["args"]["item"]);
    let invalid = json!({"operation":"Fixture.Editor.Session.Echo","args":{"item":{"displayName":"x","count":-1}}});
    assert_eq!(run(&session, invalid)["error"]["code"], "invalid_arguments");
    assert_eq!(
        run(&session, json!({"operation":"Fixture.Project.Fail"}))["error"]["code"],
        "fixture_failure"
    );
    assert_eq!(
        run(
            &session,
            json!({"operation":"Fixture.Editor.Session.Host","args":{"name":"held"}})
        )["value"],
        json!({"name":"held"})
    );
    session.shutdown();
    assert!(session.call("routeList", &json!({})).is_err());
    assert!(session.call("routeStart", &json!({"id":"late","call":args})).is_err());
}

#[test]
fn declared_routes_keep_their_scope_kind_and_agent_mark_in_the_declaration_document() {
    use acacia_editor_rs::LinkedEditors;
    let editors = acacia_editor_rs::LinkedEditorSession::default();
    let plugins = editors.plugins().into_iter().map(str::to_owned).collect();
    let document = editors.declarations(&plugins).unwrap();
    let declared = |name: &str| {
        let mut routes = document["routes"].as_array().unwrap().iter();
        routes.find(|route| route["name"] == name).unwrap().clone()
    };
    assert_eq!(
        declared("Fixture.Editor.Session.Echo"),
        json!({
            "name": "Fixture.Editor.Session.Echo",
            "description": "Return a typed item",
            "scope": "session",
            "kind": "query",
            "agent": true,
        })
    );
    assert_eq!(
        declared("Fixture.Project.Fail"),
        json!({
            "name": "Fixture.Project.Fail",
            "description": "",
            "scope": "project",
            "kind": "mutation",
            "agent": false,
        })
    );
}

fn run(session: &EditorPluginSession, call: serde_json::Value) -> serde_json::Value {
    let mut result = session.call("routeStart", &json!({"id":"test", "call":call})).unwrap();
    for _ in 0..10 {
        if result["status"] == "complete" {
            return result["outcome"].clone();
        }
        result = session.call("routePoll", &json!({"id":"test"})).unwrap();
    }
    panic!("Invocation did not settle: {result}");
}

#[route("Fixture.Editor.Session.Async", scope = "session", kind = "query")]
async fn async_host() -> Result<serde_json::Value, RouteError> {
    // Retaining an Rc proves handlers need not implement Send.
    let context = std::rc::Rc::new(EditorContext::current().unwrap());
    let mut yielded = false;
    std::future::poll_fn(|cx| {
        if std::mem::replace(&mut yielded, true) {
            std::task::Poll::Ready(())
        } else {
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
    assert!(EditorContext::current().is_ok());
    context
        .invoke("fixture.read", json!({"resumed":true}))
        .map_err(|e| RouteError::new("host", e.to_string()))
}

#[route("Fixture.Editor.Session.Pending", scope = "session")]
async fn pending() {
    struct DropCheck;
    impl Drop for DropCheck {
        fn drop(&mut self) {
            assert!(EditorContext::current().is_ok());
            DROPPED.store(true, Ordering::SeqCst);
        }
    }
    DROPPED.store(false, Ordering::SeqCst);
    let _check = DropCheck;
    std::future::pending::<()>().await;
}

#[route("Fixture.Editor.Session.DropPanic", scope = "session")]
async fn drop_panic() {
    struct BrokenDrop;
    impl Drop for BrokenDrop {
        fn drop(&mut self) {
            panic!("fixture destructor failed");
        }
    }
    let _guard = BrokenDrop;
    std::future::pending::<()>().await;
}
static DROPPED: AtomicBool = AtomicBool::new(false);

#[test]
fn async_handlers_resume_on_the_owner_and_cancel_before_unload() {
    let owner = std::thread::current().id();
    let session = EditorPluginSession::new(move |_, args| {
        assert_eq!(std::thread::current().id(), owner);
        Ok(args)
    });
    assert_eq!(
        run(&session, json!({"operation":"Fixture.Editor.Session.Async"}))["value"],
        json!({"resumed":true})
    );
    assert!(EditorContext::current().is_err());
    let start = session
        .call(
            "routeStart",
            &json!({"id":"cancel", "call":{"operation":"Fixture.Editor.Session.Pending"}}),
        )
        .unwrap();
    assert_eq!(start["status"], "pending");
    assert!(!DROPPED.load(Ordering::SeqCst));
    let cancel = session.call("routeCancel", &json!({"id":"cancel"})).unwrap();
    assert_eq!(cancel["outcome"]["error"]["code"], "cancelled");
    assert!(DROPPED.load(Ordering::SeqCst));
    assert!(session.call("routePoll", &json!({"id":"cancel"})).is_err());
    session
        .call(
            "routeStart",
            &json!({"id":"panic","call":{"operation":"Fixture.Editor.Session.DropPanic"}}),
        )
        .unwrap();
    let panicked = session.call("routeCancel", &json!({"id":"panic"})).unwrap();
    assert_eq!(panicked["outcome"]["error"]["code"], "tool_panicked");
    session
        .call(
            "routeStart",
            &json!({"id":"retire", "call":{"operation":"Fixture.Editor.Session.Pending"}}),
        )
        .unwrap();
    assert!(!DROPPED.load(Ordering::SeqCst));
    session.shutdown();
    assert!(DROPPED.load(Ordering::SeqCst));
}

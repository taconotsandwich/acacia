use acacia_editor_rs::{
    agentic::{agentic_tool, AgenticError, AgenticSchema},
    EditorContext, EditorPluginSession,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, Serialize, AgenticSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    display_name: String,
    count: u32,
}

#[agentic_tool("fixture.echo", description = "Return a typed item", kind = "query")]
fn echo(item: Item) -> Item {
    item
}

#[agentic_tool("fixture.fail")]
fn fail() -> Result<(), AgenticError> {
    Err(AgenticError::new("fixture_failure", "Expected failure"))
}

#[agentic_tool("fixture.host", kind = "query")]
fn host(name: String) -> Result<serde_json::Value, AgenticError> {
    EditorContext::current()
        .map_err(|e| AgenticError::new("context", e))?
        .invoke("fixture.read", json!({"name": name}))
        .map_err(|e| AgenticError::new("host", e))
}

#[test]
fn generated_tools_describe_decode_invoke_and_retire() {
    let session = EditorPluginSession::new(|api, args| {
        assert_eq!(api, "fixture.read");
        Ok(args)
    });
    let tools = session
        .call("agenticList", &serde_json::Value::Null)
        .unwrap();
    let echo = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "fixture.echo")
        .unwrap();
    assert_eq!(echo["kind"], "query");
    assert_eq!(echo["inputSchema"]["additionalProperties"], false);
    assert!(echo["inputSchema"]["$defs"]["Item"]["properties"]
        .get("displayName")
        .is_some());
    let args = json!({"operation":"fixture.echo","args":{"item":{"displayName":"x","count":3}}});
    assert_eq!(run(&session, args.clone())["value"], args["args"]["item"]);
    let invalid =
        json!({"operation":"fixture.echo","args":{"item":{"displayName":"x","count":-1}}});
    assert_eq!(run(&session, invalid)["error"]["code"], "invalid_arguments");
    assert_eq!(
        run(&session, json!({"operation":"fixture.fail"}))["error"]["code"],
        "fixture_failure"
    );
    assert_eq!(
        run(
            &session,
            json!({"operation":"fixture.host","args":{"name":"held"}})
        )["value"],
        json!({"name":"held"})
    );
    session.shutdown();
    assert!(session.call("agenticList", &json!({})).is_err());
    assert!(session
        .call("agenticStart", &json!({"id":"late","call":args}))
        .is_err());
}

fn run(session: &EditorPluginSession, call: serde_json::Value) -> serde_json::Value {
    let mut result = session
        .call("agenticStart", &json!({"id":"test", "call":call}))
        .unwrap();
    for _ in 0..10 {
        if result["status"] == "complete" {
            return result["outcome"].clone();
        }
        result = session.call("agenticPoll", &json!({"id":"test"})).unwrap();
    }
    panic!("Invocation did not settle: {result}");
}

#[agentic_tool("fixture.async", kind = "query")]
async fn async_host() -> Result<serde_json::Value, AgenticError> {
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
        .map_err(|e| AgenticError::new("host", e))
}

#[agentic_tool("fixture.pending")]
async fn pending() {
    struct DropCheck(std::rc::Rc<std::cell::Cell<bool>>);
    impl Drop for DropCheck {
        fn drop(&mut self) {
            assert!(EditorContext::current().is_ok());
            self.0.set(true);
        }
    }
    DROP_CHECK.with(|check| check.set(false));
    let _check = DropCheck(DROP_CHECK.with(Clone::clone));
    std::future::pending::<()>().await;
}

#[agentic_tool("fixture.dropPanic")]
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
thread_local! { static DROP_CHECK: std::rc::Rc<std::cell::Cell<bool>> = std::rc::Rc::default(); }

#[test]
fn async_handlers_resume_on_the_owner_and_cancel_before_unload() {
    let owner = std::thread::current().id();
    let session = EditorPluginSession::new(move |_, args| {
        assert_eq!(std::thread::current().id(), owner);
        Ok(args)
    });
    assert_eq!(
        run(&session, json!({"operation":"fixture.async"}))["value"],
        json!({"resumed":true})
    );
    assert!(EditorContext::current().is_err());
    let start = session
        .call(
            "agenticStart",
            &json!({"id":"cancel", "call":{"operation":"fixture.pending"}}),
        )
        .unwrap();
    assert_eq!(start["status"], "pending");
    assert!(!DROP_CHECK.with(|check| check.get()));
    let cancel = session
        .call("agenticCancel", &json!({"id":"cancel"}))
        .unwrap();
    assert_eq!(cancel["outcome"]["error"]["code"], "cancelled");
    assert!(DROP_CHECK.with(|check| check.get()));
    assert!(session
        .call("agenticPoll", &json!({"id":"cancel"}))
        .is_err());
    session
        .call(
            "agenticStart",
            &json!({"id":"panic","call":{"operation":"fixture.dropPanic"}}),
        )
        .unwrap();
    let panicked = session
        .call("agenticCancel", &json!({"id":"panic"}))
        .unwrap();
    assert_eq!(panicked["outcome"]["error"]["code"], "tool_panicked");
    session
        .call(
            "agenticStart",
            &json!({"id":"retire", "call":{"operation":"fixture.pending"}}),
        )
        .unwrap();
    assert!(!DROP_CHECK.with(|check| check.get()));
    session.shutdown();
    assert!(DROP_CHECK.with(|check| check.get()));
}

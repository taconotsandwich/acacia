use super::*;

const ACTIVE_TOOL: &str = "Acacia.Editor.Window.Viewport.ActiveTool";

fn request() -> EditorHostRequest {
    EditorHostRequest::new(ACTIVE_TOOL).with_argument("id", "world".into())
}

fn active(host: &mut EditorFixture) -> String {
    let response = host.dispatch(request());
    assert!(response.is_success(), "{response:?}");
    response.value.unwrap().as_str().unwrap().to_owned()
}

fn set(host: &mut EditorFixture, id: &str) -> EditorHostResponse {
    host.dispatch(request().with_argument("value", id.into()))
}

#[test]
fn viewport_active_tool_gets_sets_and_refuses_unknown_or_inactive_tools() {
    let mut host = EditorFixture::new();
    host.session.replace_declared_tools(vec![
        crate::state::ToolEntry::declared("health", "Health", "assets/icons/health.png", 0)
            .with_component_target(Some("test.Health".into())),
    ]);
    assert_eq!(active(&mut host), "select");
    assert!(set(&mut host, "move").is_success());
    assert_eq!(active(&mut host), "move");
    assert!(set(&mut host, "universal").is_success());
    assert_eq!(active(&mut host), "universal");
    assert!(set(&mut host, "rect").is_success());
    assert_eq!(active(&mut host), "rect");
    assert!(!set(&mut host, "unknown").is_success());
    assert_eq!(active(&mut host), "rect");
    assert!(!set(&mut host, "health").is_success());
    assert_eq!(active(&mut host), "rect");
    assert!(
        !host
            .dispatch(request().with_argument("value", EditorHostValue::U64(1)))
            .is_success()
    );
    assert_eq!(active(&mut host), "rect");
    assert!(host.session.undo().is_success());
    assert_eq!(active(&mut host), "universal");
    assert!(host.session.undo().is_success());
    assert_eq!(active(&mut host), "move");
    assert!(host.session.undo().is_success());
    assert_eq!(active(&mut host), "select");
}

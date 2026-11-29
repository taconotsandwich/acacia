use super::*;
use acacia_editor_protocol::routes::api;

fn capture(services: &Rc<EditorServices>, operation: &str) -> Value {
    let submitted = invoke(
        services,
        "agentic.run",
        json!({"operation":operation,"args":{"width":64,"height":48},"maxBytes":1048576}),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    finish(services, serde_json::to_value(submitted.value).unwrap())
}

#[test]
fn a_session_with_no_device_says_so_at_each_capture_and_keeps_working() {
    let services = fixture();
    services
        .offscreen_renderers
        .set(Err("Capture is unavailable: no device".into()))
        .unwrap();
    for _ in 0..2 {
        let job = capture(&services, api::VIEWPORT_RENDER_FRAME);
        assert_eq!(job["status"], "failed", "{job}");
        assert_eq!(
            job["result"]["error"]["message"],
            "Capture is unavailable: no device"
        );
    }
    let other = invoke(
        &services,
        "agentic.run",
        json!({"operation":"fixture.agentic.create","args":{"name":"Still works"}}),
    );
    let other = finish(&services, serde_json::to_value(other.value).unwrap());
    assert_eq!(other["status"], "succeeded", "{other}");
    services.shutdown_with_host();
}

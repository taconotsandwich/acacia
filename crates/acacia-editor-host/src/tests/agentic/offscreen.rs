use super::*;
use acacia_editor_protocol::routes::api;
use base64::Engine;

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
fn a_headless_session_lists_and_draws_its_frames_with_no_window() {
    // A machine with no device reports it; the next test pins that path.
    if acacia_gpu_test_support::linked_gpu().is_none() {
        return;
    }
    let services = fixture();
    for operation in [api::VIEWPORT_RENDER_FRAME, api::GAME_VIEW_RENDER_FRAME] {
        let listed = invoke(&services, "agentic.list", json!({"operation":operation}));
        assert!(listed.is_success(), "{listed:?}");

        let job = capture(&services, operation);
        assert_eq!(job["status"], "succeeded", "{operation}: {job}");
        let result = &job["result"];
        let frame = &result["value"];
        assert_eq!(frame["width"], 64, "{operation}: {frame}");
        assert_eq!(frame["height"], 48, "{operation}: {frame}");
        let png = base64::engine::general_purpose::STANDARD
            .decode(result["images"][0]["pngBase64"].as_str().unwrap())
            .unwrap();
        assert!(png.starts_with(b"\x89PNG"), "{operation}");
    }
    services.shutdown_with_host();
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

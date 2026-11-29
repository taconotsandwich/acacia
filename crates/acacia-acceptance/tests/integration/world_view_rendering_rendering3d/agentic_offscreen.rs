use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_host::{editor_services::EditorServices, session_thread::SessionThread};
use acacia_editor_protocol::{agentic::request, routes::api};
use base64::Engine;
use serde_json::json;

#[test]
fn a_headless_session_lists_and_draws_its_frames_with_no_window() {
    crate::initialize_editor_registry();
    // A machine with no device reports it; Host pins that path.
    if acacia_gpu_test_support::linked_gpu().is_none() {
        return;
    }
    let owner = SessionThread::spawn_services(|| {
        let mut state = EditorState::default();
        state.new_world("assets/worlds/main.acacia");
        EditorServices::headless(EditorSession::from_state(state))
    })
    .unwrap();
    let services = owner.handle();
    for operation in [api::VIEWPORT_RENDER_FRAME, api::GAME_VIEW_RENDER_FRAME] {
        let listed =
            services.dispatch(request("agentic.list", json!({"operation":operation})).unwrap());
        assert!(listed.is_success(), "{listed:?}");

        let submitted = services.dispatch(
            request(
                "agentic.run",
                json!({"operation":operation,"args":{"width":64,"height":48},"maxBytes":1048576}),
            )
            .unwrap(),
        );
        assert!(submitted.is_success(), "{submitted:?}");
        let submitted = serde_json::to_value(submitted.value).unwrap();
        let id = submitted["jobId"].as_str().unwrap();
        let job = (0..20)
            .find_map(|_| {
                let response =
                    services.dispatch(request("agentic.observe", json!({"jobId":id})).unwrap());
                assert!(response.is_success(), "{response:?}");
                let job = serde_json::to_value(response.value).unwrap()["job"].clone();
                matches!(
                    job["status"].as_str(),
                    Some("succeeded" | "failed" | "cancelled")
                )
                .then_some(job)
            })
            .expect("Invocation never settled");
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
    owner.stop().unwrap();
}

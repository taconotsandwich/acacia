use super::{AssetPreviewAnswer, AssetPreviewState};

#[test]
fn preview_answer_wire_format_round_trips() {
    let pending = AssetPreviewAnswer::pending(7);
    let pending_json = serde_json::to_value(&pending).expect("serialize");
    assert_eq!(pending_json, serde_json::json!({ "request": 7, "status": "pending" }));
    assert_eq!(
        serde_json::from_value::<AssetPreviewAnswer>(pending_json).unwrap(),
        pending
    );

    let ready = AssetPreviewAnswer::ready(9, "Kick", "48 kHz");
    let ready_json = serde_json::to_value(&ready).expect("serialize");
    assert_eq!(
        ready_json,
        serde_json::json!({ "request": 9, "status": "ready", "detail": "Kick", "message": "48 kHz" })
    );
    assert_eq!(serde_json::from_value::<AssetPreviewAnswer>(ready_json).unwrap(), ready);

    let minimal_ready = serde_json::json!({ "request": 11, "status": "ready" });
    assert_eq!(
        serde_json::from_value::<AssetPreviewAnswer>(minimal_ready).unwrap(),
        AssetPreviewAnswer {
            request: 11,
            state: AssetPreviewState::Ready {
                detail: String::new(),
                message: String::new(),
            },
        }
    );
}

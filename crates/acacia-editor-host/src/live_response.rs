use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

/// Wrap a live-route success value in the same `{value,error,message,refreshHints}`
/// envelope the host responses use, so every wire reply is uniform.
pub fn live_success_response(value: serde_json::Value) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}

/// A live-route error in the shared response envelope.
pub fn live_error_response(message: &str) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, message)
}

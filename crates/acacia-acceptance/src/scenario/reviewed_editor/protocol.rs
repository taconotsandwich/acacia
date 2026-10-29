use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::fixture::{CAMERA_ID, DISABLED_ROOT_ID};

const SNAPSHOT_API: &str = "Acacia.Editor.Headless.Snapshot";
const SELECTION_API: &str = "Acacia.Editor.World.Selection.Set";
const RENAME_API: &str = "Acacia.Editor.World.WorldNodes.Rename";
const SET_ENABLED_API: &str = "Acacia.Editor.World.WorldNodes.SetEnabled";

pub(super) fn reviewed_sequence() -> Vec<EditorHostRequest> {
    vec![
        EditorHostRequest::new(SELECTION_API)
            .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned())),
        EditorHostRequest::new(RENAME_API)
            .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned()))
            .with_argument("name", EditorHostValue::String("Main Camera".to_owned())),
        EditorHostRequest::new(SET_ENABLED_API)
            .with_argument("node", EditorHostValue::String(DISABLED_ROOT_ID.to_owned()))
            .with_argument("enabled", EditorHostValue::Bool(true)),
    ]
}

pub(super) fn expected_sequence_responses() -> Vec<EditorHostResponse> {
    vec![
        successful_command(
            "Node selection updated.",
            &["Inspector", "Console", "History"],
        ),
        successful_command(
            &format!("Renamed node {CAMERA_ID} to Main Camera."),
            &["World", "Inspector", "Console", "History"],
        ),
        successful_command(
            &format!("Updated node {DISABLED_ROOT_ID} active state."),
            &["World", "Inspector", "Console", "History"],
        ),
    ]
}

pub(super) fn snapshot_request() -> EditorHostRequest {
    EditorHostRequest::new(SNAPSHOT_API)
}

pub(super) fn malformed_rename_request() -> EditorHostRequest {
    EditorHostRequest::new(RENAME_API)
        .with_argument("node", EditorHostValue::String(CAMERA_ID.to_owned()))
}

pub(super) fn expected_malformed_response() -> EditorHostResponse {
    EditorHostResponse {
        value: None,
        error: Some(EditorHostError {
            kind: EditorHostErrorKind::InvalidArguments,
            message: format!("Route '{RENAME_API}' requires argument 'name'."),
        }),
        message: String::new(),
        refresh_hints: Vec::new(),
    }
}

fn successful_command(message: &str, hints: &[&str]) -> EditorHostResponse {
    EditorHostResponse {
        value: None,
        error: None,
        message: message.to_owned(),
        refresh_hints: hints.iter().map(|hint| (*hint).to_owned()).collect(),
    }
}

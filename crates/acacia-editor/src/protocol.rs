use crate::{
    host::EditorHost,
    session::{EditorRefreshHint, EditorSession},
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};

#[path = "protocol/replay.rs"]
mod replay;
#[cfg(feature = "test-support")]
#[path = "protocol/snapshot.rs"]
pub mod snapshot;

pub use replay::{
    DEFAULT_REPLAY_MAX_PAYLOAD_BYTES, DEFAULT_REPLAY_MAX_STEPS, SESSION_LOG_FORMAT_VERSION, SessionReplayEntry,
    SessionReplayError, SessionReplayLog, SessionReplayMismatch, SessionReplayOptions, SessionReplayReport,
    record_session_line, replay_session_log,
};

pub fn session_error_json(message: &str) -> String {
    acacia_editor_protocol::encode_response_or_fallback(&EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        message,
    ))
}

fn parse_refresh_hints(hints: &[String]) -> Vec<EditorRefreshHint> {
    hints
        .iter()
        .filter_map(|hint| match hint.as_str() {
            "World" => Some(EditorRefreshHint::World),
            "Assets" => Some(EditorRefreshHint::Assets),
            "Inspector" => Some(EditorRefreshHint::Inspector),
            "Console" => Some(EditorRefreshHint::Console),
            "History" => Some(EditorRefreshHint::History),
            "Project" => Some(EditorRefreshHint::Project),
            "Jobs" => Some(EditorRefreshHint::Jobs),
            _ => None,
        })
        .collect()
}

/// The typed refresh hints `response` carries.
///
/// A response names its hints as wire strings so it can cross a socket. Every
/// surface that has to repaint after a command -- the NDJSON line dispatcher
/// here, the session thread's reply in `acacia-editor-host` -- reads them back
/// through this one function, so the names cannot drift apart.
pub fn refresh_hints(response: &EditorHostResponse) -> Vec<EditorRefreshHint> {
    parse_refresh_hints(&response.refresh_hints)
}

pub struct SessionLineOutcome {
    pub json: String,
    pub hints: Vec<EditorRefreshHint>,
}

pub fn session_line_from_response(response: EditorHostResponse) -> SessionLineOutcome {
    let hints = refresh_hints(&response);
    let json = acacia_editor_protocol::encode_response_or_fallback(&response);
    SessionLineOutcome { json, hints }
}

pub fn dispatch_session_line(host: &EditorHost, session: &mut EditorSession, line: &str) -> SessionLineOutcome {
    session_line_from_response(host.dispatch_json_response(session, line))
}

#[cfg(test)]
#[path = "tests/protocol/mod.rs"]
mod tests;

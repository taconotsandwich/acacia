use super::*;
use acacia_editor_protocol::control::{
    ControlGuard,
    dispatch::{QueuedRequest, dispatch_request},
};
use std::{path::PathBuf, time::Duration};

impl SessionHandle {
    /// Serve the editor socket verbs against this running session, and name
    /// the socket in the record of the editor that hosts it. The record names
    /// the socket only while it answers.
    ///
    /// Observation and `run` calls to the routes marked `off_thread` answer from
    /// the board on the connection's own thread, so they never wait behind a busy
    /// session thread. Plain routes are rejected and must go through `run`.
    pub fn start_control(&self, path: PathBuf) -> std::io::Result<ControlGuard> {
        let handle = self.clone();
        let mut control = acacia_editor_protocol::control::spawn(path, move |line, stop| {
            if let Some(board) = &handle.board {
                board.touch();
            }
            if let Some(reply) = handle.preflight_control(line) {
                return reply;
            }
            dispatch_request(line, stop, Duration::from_secs(10), |request| {
                handle.post_control(request)
            })
        })?;
        let presence = self
            .with_session(|session| session.project_lock().presence().cloned())
            .flatten();
        if let (Some(presence), Some(board)) = (presence, &self.board) {
            control.announce(presence, board.session_id())?;
        }
        Ok(control)
    }

    /// Answer an off-thread verb request, or reject any non-verb route before
    /// it reaches the session thread.
    fn preflight_control(&self, line: &str) -> Option<String> {
        let request = acacia_editor_protocol::decode_request(line).ok()?;
        if acacia_editor_protocol::routes::agentic_route(&request.api).is_none() {
            let response = EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' is not accepted on the editor socket; call it through '{}'",
                    request.api,
                    acacia_editor_protocol::routes::api::AGENTIC_RUN
                ),
            );
            return Some(acacia_editor_protocol::encode_response_or_fallback(&response));
        }
        let response = self.answer_off_thread(&request)?;
        Some(acacia_editor_protocol::encode_response_or_fallback(&response))
    }

    /// The reply to an invocation request any thread can answer.
    pub(super) fn answer_off_thread(&self, request: &EditorHostRequest) -> Option<EditorHostResponse> {
        let board = self.board.as_ref()?;
        let response = crate::agentic::answer_off_thread(board, &self.read().snapshot, request)?;
        // The session thread hands a window close request to the frontend and
        // cancels any unfinished headless runs at its next tick.
        if board.window_close_waits() || (board.closing() && board.jobs.has_unfinished()) {
            self.inbox.rouse();
        }
        Some(response)
    }

    fn post_control(&self, request: QueuedRequest) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (reply, _) = mpsc::channel();
        self.inbox
            .send(SessionMessage::Run(
                Box::new(move |state| {
                    request.execute(|line| {
                        let response = match acacia_editor_protocol::decode_request(line) {
                            Ok(request) => state.dispatch(request),
                            Err(error) => EditorHostResponse::error(
                                EditorHostErrorKind::InvalidArguments,
                                format!("Invalid editor host request JSON: {error}"),
                            ),
                        };
                        acacia_editor_protocol::encode_response_or_fallback(&response)
                    });
                    EditorHostResponse::success(None)
                }),
                reply,
            ))
            .map_err(|_| SESSION_THREAD_CLOSED.into())
    }
}

#[cfg(test)]
#[path = "../tests/session_thread/control.rs"]
mod tests;

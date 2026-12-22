use super::*;
use crate::control::{ControlGuard, dispatch::QueuedRequest};
use std::{path::PathBuf, time::Duration};

impl SessionHandle {
    /// Serve the editor socket verbs against this running session.
    ///
    /// Observation, session identity, and direct `run` calls (`jobs.cancel`,
    /// `jobs.artifact`, `session.status`) answer from the board on the
    /// connection's own thread, so they never wait behind a busy session
    /// thread. Plain routes are rejected and must go through `run`.
    pub fn start_control(&self, path: PathBuf) -> std::io::Result<ControlGuard> {
        let handle = self.clone();
        let mut control = crate::control::spawn(path, move |line, stop| {
            if let Some(board) = &handle.board {
                board.touch();
            }
            if let Some(reply) = handle.preflight_control(line) {
                return reply;
            }
            crate::control::dispatch::dispatch_request(line, stop, Duration::from_secs(10), |request| {
                handle.post_control(request)
            })
        })?;
        let response = self.dispatch(EditorHostRequest::new(
            acacia_editor_protocol::routes::api::AGENTIC_SESSION,
        ));
        if response.is_success() {
            let handle = self.clone();
            let value = serde_json::to_value(response.value).map_err(std::io::Error::other)?;
            let record = serde_json::from_value(value).map_err(std::io::Error::other)?;
            control.track_session(record, move || {
                let project = handle.read().snapshot.project_path.clone();
                (!project.is_empty()).then(|| PathBuf::from(project))
            })?;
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
        crate::agentic::answer_off_thread(self.board.as_ref()?, &self.read().snapshot, request)
    }

    fn post_control(&self, request: QueuedRequest) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (reply, _) = mpsc::channel();
        self.commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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

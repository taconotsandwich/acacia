use super::*;
use crate::control::{ControlGuard, dispatch::QueuedRequest};
use acacia_editor_protocol::routes::{RouteBinding, RouteKind, route_spec};
use std::{path::PathBuf, time::Duration};

impl SessionHandle {
    /// Serve the canonical editor protocol against this running session.
    ///
    /// A host query is answered from the published snapshot on the connection's
    /// own thread, as [`Self::dispatch`] answers it, so it never waits behind a
    /// command the session thread is busy with, and so are observing and
    /// cancelling invocations. Everything else, live queries such as a rendered
    /// frame included, runs on the session thread.
    pub fn start_control(&self, path: PathBuf) -> std::io::Result<ControlGuard> {
        let handle = self.clone();
        let mut control = crate::control::spawn(path, move |line, stop| {
            if let Some(reply) = handle.answer_snapshot_query(line) {
                return reply;
            }
            crate::control::dispatch::dispatch_request(
                line,
                stop,
                Duration::from_secs(10),
                |request| handle.post_control(request),
            )
        })?;
        let response = self.dispatch(EditorHostRequest::new("agentic.session"));
        if response.is_success() {
            let handle = self.clone();
            control.track_session(
                serde_json::to_value(response.value).map_err(std::io::Error::other)?,
                move || {
                    let project = handle.read().snapshot.project_path.clone();
                    (!project.is_empty()).then(|| PathBuf::from(project))
                },
            )?;
        }
        Ok(control)
    }

    /// The reply to `line` from the published snapshot, when it is a request
    /// for a host-bound query.
    fn answer_snapshot_query(&self, line: &str) -> Option<String> {
        let request = acacia_editor_protocol::decode_request(line).ok()?;
        if let Some(response) = self.answer_off_thread(&request) {
            return Some(acacia_editor_protocol::encode_response_or_fallback(
                &response,
            ));
        }
        let spec = route_spec(&request.api)?;
        if spec.kind != RouteKind::Query || !matches!(spec.binding, RouteBinding::Host(_)) {
            return None;
        }
        let response = self.queries.dispatch(&request)?;
        Some(acacia_editor_protocol::encode_response_or_fallback(
            &response,
        ))
    }

    /// The reply to an invocation request any thread can answer.
    pub(super) fn answer_off_thread(
        &self,
        request: &EditorHostRequest,
    ) -> Option<EditorHostResponse> {
        let project = self.read().snapshot.project_path.clone();
        crate::agentic::answer_off_thread(
            self.board.as_ref()?,
            (!project.is_empty()).then(|| PathBuf::from(project)),
            request,
        )
    }

    fn post_control(&self, request: QueuedRequest) -> Result<(), String> {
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
            .map_err(|_| SESSION_THREAD_CLOSED.to_owned())
    }
}

#[cfg(test)]
#[path = "../tests/session_thread/control.rs"]
mod tests;

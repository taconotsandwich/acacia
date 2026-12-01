//! Inspecting the running session on a panel's behalf. The session may be behind
//! a pipe, so this reads only what the backend answers. An answer that left the
//! session before the one asked about began stops here.

use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};

use crate::session::EditorSession;

use super::PlayDomain;

impl InspectionTransport for PlayDomain {
    fn session(&self) -> Option<PlaySessionId> {
        if !self.session_state.is_active() {
            return None;
        }
        self.backend.as_ref()?.inspection_session()
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        if !self.session_state.is_active() {
            return Err(InspectionUnavailable::NoSession);
        }
        let backend = self.backend.as_mut().ok_or(InspectionUnavailable::NoSession)?;
        let requested = request.session;
        backend.inspect(request)?.scoped_to(requested)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        if !self.session_state.is_active() {
            return Err(InspectionUnavailable::NoSession);
        }
        let backend = self.backend.as_mut().ok_or(InspectionUnavailable::NoSession)?;
        let requested = request.session;
        backend.inspection_command(request)?.scoped_to(requested)
    }
}

impl InspectionTransport for EditorSession {
    fn session(&self) -> Option<PlaySessionId> {
        self.play.session()
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        self.play.capture(request)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.play.command(request)
    }
}

impl EditorSession {
    /// The running Play session, for a request to name. `None` outside Play.
    pub fn play_inspection_session(&self) -> Option<PlaySessionId> {
        InspectionTransport::session(self)
    }

    /// Ask the running Play session for a domain's snapshot.
    pub fn inspect_play(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::capture(self, request)
    }

    /// Hand a domain of the running Play session a command.
    pub fn command_play(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::command(self, request)
    }
}

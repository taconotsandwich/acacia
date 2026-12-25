//! Inspecting the running session on a panel's behalf. The session may be behind
//! a pipe, so this reads only what the backend answers. An answer that left the
//! session before the one asked about began stops here.

use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};

use crate::session::EditorSession;

use super::error::SessionPlayError;
use super::instance::PlayInstance;

impl InspectionTransport for PlayInstance {
    fn session(&self) -> Option<PlaySessionId> {
        if !self.state.is_active() {
            return None;
        }
        self.backend.as_ref()?.inspection_session()
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        if !self.state.is_active() {
            return Err(InspectionUnavailable::NoSession);
        }
        let backend = self.backend.as_mut().ok_or(InspectionUnavailable::NoSession)?;
        let requested = request.session;
        backend.inspect(request)?.scoped_to(requested)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        if !self.state.is_active() {
            return Err(InspectionUnavailable::NoSession);
        }
        let backend = self.backend.as_mut().ok_or(InspectionUnavailable::NoSession)?;
        let requested = request.session;
        backend.inspection_command(request)?.scoped_to(requested)
    }
}

impl InspectionTransport for EditorSession {
    fn session(&self) -> Option<PlaySessionId> {
        self.active_inspection_session()
    }

    fn set_waker(&self, waker: std::task::Waker) {
        EditorSession::set_waker(self, waker);
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        self.inspect_active(request)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.command_active(request)
    }
}

impl EditorSession {
    /// The running Play session, for a request to name. `None` outside Play.
    pub fn play_inspection_session(&self) -> Option<PlaySessionId> {
        self.play.focused().session()
    }

    /// Ask the running Play session for a domain's snapshot.
    pub fn inspect_play(&mut self, request: InspectionRequest) -> InspectionReply {
        self.play.focused_mut().capture(request)
    }

    /// Hand a domain of the running Play session a command.
    pub fn command_play(&mut self, request: InspectionRequest) -> InspectionReply {
        self.play.focused_mut().command(request)
    }

    /// The running game `name` of Play, to inspect whether or not it has the
    /// focus.
    pub(crate) fn play_game_inspection(
        &mut self,
        name: &str,
    ) -> Result<&mut dyn InspectionTransport, SessionPlayError> {
        let index = self.play.running_game(name)?;
        Ok(&mut self.play.instances[index])
    }
}

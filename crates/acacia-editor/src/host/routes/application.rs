use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::ApplicationRoute, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

#[path = "application/play.rs"]
mod play_routes;

use crate::{
    host::{command_response, queries::session as snapshot_queries},
    session::EditorCommandResult,
};

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: ApplicationRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        ApplicationRoute::EditorApplicationSession => {
            snapshot_queries::session_summary(&session.snapshot())
        }
        ApplicationRoute::EditorApplicationPlayModeState => {
            snapshot_queries::play_mode_state(&session.snapshot())
        }
        ApplicationRoute::EditorApplicationEnterPlayMode => play_routes::enter(session),
        ApplicationRoute::EditorApplicationPausePlayMode => play_routes::pause(session),
        ApplicationRoute::EditorApplicationStepFrame => {
            let frames = request
                .arguments
                .get("frames")
                .and_then(EditorHostValue::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            play_routes::step(session, frames)
        }
        ApplicationRoute::EditorApplicationExitPlayMode => play_routes::exit(session),
        ApplicationRoute::EditorApplicationPlayStateSnapshot => play_routes::snapshot(session),
        ApplicationRoute::EditorApplicationSendCommand => {
            play_routes::send_command(session, request)
        }
        ApplicationRoute::EditorApplicationSendInput => play_routes::send_input(session, request),
        ApplicationRoute::EditorApplicationSendPointer => {
            play_routes::send_pointer(session, request)
        }
        ApplicationRoute::EditorApplicationRenderFrame => {
            play_routes::render_frame(session, request)
        }
        ApplicationRoute::EditorApplicationSaveCurrentWorld
        | ApplicationRoute::EditorApplicationSaveAll => {
            command_response(session.save_world(), None)
        }
        ApplicationRoute::EditorApplicationRepaintAll => command_response(
            EditorCommandResult::no_op("Repaint requested.", "editor", Vec::new()),
            None,
        ),
    }
}

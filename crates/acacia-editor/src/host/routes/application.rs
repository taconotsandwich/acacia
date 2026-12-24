use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::ApplicationRoute};

#[path = "application/inspection.rs"]
mod inspection_routes;
#[path = "application/play.rs"]
mod play_routes;

use crate::{
    host::{queries::session as snapshot_queries, route_args::optional_integer_arg_in, values::command_response},
    session::EditorCommandResult,
};

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: ApplicationRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        ApplicationRoute::EditorApplicationSession => snapshot_queries::session_summary(&session.snapshot()),
        ApplicationRoute::EditorApplicationPlayModeState => snapshot_queries::play_mode_state(&session.snapshot()),
        ApplicationRoute::EditorApplicationPlayInspectionSession => {
            inspection_routes::running_session(session, request)
        }
        ApplicationRoute::EditorApplicationPlayInspect => inspection_routes::inspect(session, request),
        ApplicationRoute::EditorApplicationPlayInspectionCommand => inspection_routes::command(session, request),
        ApplicationRoute::EditorApplicationEnterPlayMode => play_routes::enter(session, request),
        ApplicationRoute::EditorApplicationPlayPlans => play_routes::plans(session),
        ApplicationRoute::EditorApplicationChoosePlayPlan => play_routes::choose_plan(session, request),
        ApplicationRoute::EditorApplicationFocusPlayGame => play_routes::focus(session, request),
        ApplicationRoute::EditorApplicationPausePlayMode => play_routes::pause(session),
        ApplicationRoute::EditorApplicationStepFrame => {
            match optional_integer_arg_in(request, "frames", 1..=u32::MAX) {
                Ok(frames) => play_routes::step(session, frames.unwrap_or(1)),
                Err(response) => response,
            }
        }
        ApplicationRoute::EditorApplicationExitPlayMode => play_routes::exit(session),
        ApplicationRoute::EditorApplicationPlayStateSnapshot => play_routes::snapshot(session),
        ApplicationRoute::EditorApplicationSendCommand => play_routes::send_command(session, request),
        ApplicationRoute::EditorApplicationSendInput => play_routes::send_input(session, request),
        ApplicationRoute::EditorApplicationSendPointer => play_routes::send_pointer(session, request),
        ApplicationRoute::EditorApplicationRenderFrame => play_routes::render_frame(session, request),
        ApplicationRoute::EditorApplicationSaveCurrentWorld | ApplicationRoute::EditorApplicationSaveAll => {
            command_response(session.save_world(), None)
        }
        ApplicationRoute::EditorApplicationRepaintAll => command_response(
            EditorCommandResult::no_op("Repaint requested.", "editor", Vec::new()),
            None,
        ),
    }
}

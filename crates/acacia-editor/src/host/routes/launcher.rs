use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::LauncherRoute};

use crate::session::EditorSession;

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: LauncherRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    session.dispatch_launcher_route(route, request)
}

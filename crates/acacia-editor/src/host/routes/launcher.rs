use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::LauncherRoute};

use crate::{host::string_arg, session::EditorSession};

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: LauncherRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        LauncherRoute::LauncherLauncherOpenProject => session.open_project_route(request),
        _ => session.dispatch_launcher_route(route, request),
    }
}

impl EditorSession {
    /// Open the project in this session, once it is on the launcher's list.
    fn open_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let replacement = match self.prepare_project_replacement(&path) {
            Ok(replacement) => replacement,
            Err(error) => {
                return EditorHostResponse::error(EditorHostErrorKind::State, format!("Open project failed: {error}"));
            }
        };
        match self.record_opened_project(&path) {
            Ok(project) => {
                self.commit_project_replacement(replacement);
                EditorHostResponse::success(project)
            }
            Err(error) => EditorHostResponse::error(error.kind, format!("Open project failed: {}", error.message)),
        }
    }
}

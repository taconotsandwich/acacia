use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::EditorJobId;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

use super::EditorServices;

impl LiveRouteServices for EditorServices {
    fn start_navmesh_bake(&self, bake: NavBakeRequest) -> Option<EditorJobId> {
        self.background
            .request_navmesh_bake(&mut self.session.borrow_mut(), bake)
    }

    fn managed_tool_query(
        &self,
        callback: &str,
        request: &EditorHostRequest,
    ) -> Result<EditorHostValue, String> {
        crate::managed_editor::tool_query(callback, request).map_err(|error| error.to_string())
    }

    fn request_viewport_frame(&self) {
        self.render
            .request_viewport(crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    fn raise_event(&self, kind: &str) -> bool {
        self.editor_events.raise_package_event(kind)
    }
}

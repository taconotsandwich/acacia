use acacia_editor_protocol::{
    routes::AuthoringRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
};

use super::EditorServices;

impl EditorServices {
    pub(crate) fn terrain_shape_tool_route(
        &self,
        route: AuthoringRoute,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if route == AuthoringRoute::Terrain2DShapeToolSelectionChanged {
            self.editor_events.terrain_point_selection_changed();
            return EditorHostResponse::success(None);
        }
        match crate::managed_editor::terrain_shape_tool(request) {
            Ok(value) => {
                if route == AuthoringRoute::Terrain2DShapeToolSetSelectedPoint {
                    self.render
                        .request_viewport(super::VIEWPORT_SINGLE_FRAME_REQUEST);
                }
                EditorHostResponse::success(Some(value))
            }
            Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
        }
    }
}

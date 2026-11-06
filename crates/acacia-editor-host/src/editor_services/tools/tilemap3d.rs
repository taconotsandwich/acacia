use super::EditorServices;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::AuthoringRoute,
};

impl EditorServices {
    pub(crate) fn tilemap_brush_route(
        &self,
        route: AuthoringRoute,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if route == AuthoringRoute::Tilemap3DBrushChanged {
            self.editor_events.tilemap_brush_changed();
            self.render
                .request_viewport(super::VIEWPORT_SINGLE_FRAME_REQUEST);
            return EditorHostResponse::success(None);
        }
        match crate::managed_editor::tilemap_brush(request) {
            Ok(value) => {
                if route == AuthoringRoute::Tilemap3DBrushSetState {
                    self.render
                        .request_viewport(super::VIEWPORT_SINGLE_FRAME_REQUEST);
                }
                EditorHostResponse::success(Some(value))
            }
            Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
        }
    }
}

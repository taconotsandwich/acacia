use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::EditorJobId;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use super::EditorServices;

impl LiveRouteServices for EditorServices {
    fn start_nav_mesh_bake(&self, bake: NavBakeRequest) -> Option<EditorJobId> {
        self.background
            .request_nav_mesh_bake(&mut self.session.borrow_mut(), bake)
    }

    fn dispatch_managed_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        self.dispatch_package_managed_route(request)
    }

    fn request_viewport_frame(&self) {
        self.render
            .request_viewport(crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    fn raise_event(&self, kind: &str) -> bool {
        self.editor_events.raise_package_event(kind)
    }

    fn with_viewport_world(&self, visit: &mut dyn FnMut(&acacia_ecs::World)) -> bool {
        self.render
            .with_viewport_ref(|view| {
                if let Some(world) = view.world() {
                    visit(world);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
    }

    fn with_session_mut(&self, action: &mut dyn FnMut(&mut acacia_editor::session::EditorSession)) -> bool {
        action(&mut self.session.borrow_mut());
        true
    }

    fn project_path(&self) -> Option<String> {
        let path = self.session.borrow().project_path().to_owned();
        (!path.is_empty()).then_some(path)
    }
}

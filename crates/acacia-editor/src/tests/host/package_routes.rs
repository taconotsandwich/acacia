use crate::host::NavBakeRequest;
use crate::host::package_routes::{LiveRouteServices, ManagedToolQueryError, PackageLiveRouteHandler, dispatch_live};
use crate::session::EditorJobId;
use acacia_editor_protocol::routes::PackageRoute;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

const PACKAGE: &str = "acacia-live-route-test";

struct NoServices;

impl LiveRouteServices for NoServices {
    fn start_nav_mesh_bake(&self, _bake: NavBakeRequest) -> Option<EditorJobId> {
        None
    }

    fn managed_tool_query(
        &self,
        callback: &str,
        _request: &EditorHostRequest,
    ) -> Result<EditorHostValue, ManagedToolQueryError> {
        Err(ManagedToolQueryError::QueryReplyMessage(format!(
            "no managed tool answers {callback}"
        )))
    }

    fn request_viewport_frame(&self) {}

    fn raise_event(&self, _kind: &str) -> bool {
        false
    }
}

const HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: PACKAGE,
    dispatch: live_only,
};

fn live_only(
    _services: &dyn LiveRouteServices,
    route: PackageRoute,
    _request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    (route.operation == "Live").then(|| EditorHostResponse::success(Some("live".into())))
}

fn route(package: &'static str, operation: &'static str) -> PackageRoute {
    PackageRoute { package, operation }
}

#[test]
fn a_live_handler_answers_its_package_and_leaves_the_rest_to_the_session() {
    crate::initialize_editor_registry();
    let request = EditorHostRequest::new("Acacia.Editor.Session.Test.Live");
    let live = dispatch_live(&NoServices, route(PACKAGE, "Live"), &request).unwrap();
    assert_eq!(live.value, Some("live".into()));
    assert!(dispatch_live(&NoServices, route(PACKAGE, "SessionOnly"), &request).is_none());
    assert!(dispatch_live(&NoServices, route("acacia-unregistered", "Live"), &request).is_none());
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(super::play_plans::MATCH);
    registry.add(super::play_plans::NAMESAKE);
}

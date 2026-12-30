use std::cell::{Cell, RefCell};

use crate::host::NavBakeRequest;
use crate::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, dispatch_live};
use crate::session::EditorJobId;
use acacia_editor_protocol::routes::PackageRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

const PACKAGE: &str = "acacia-live-route-test";

struct MockServices {
    response: RefCell<EditorHostResponse>,
    frames: Cell<u32>,
}

impl MockServices {
    fn new(response: EditorHostResponse) -> Self {
        Self {
            response: RefCell::new(response),
            frames: Cell::new(0),
        }
    }
}

impl LiveRouteServices for MockServices {
    fn start_nav_mesh_bake(&self, _bake: NavBakeRequest) -> Option<EditorJobId> {
        None
    }

    fn dispatch_managed_route(&self, _request: &EditorHostRequest) -> EditorHostResponse {
        self.response.borrow().clone()
    }

    fn request_viewport_frame(&self) {
        self.frames.set(self.frames.get() + 1);
    }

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
    let services = MockServices::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let request = EditorHostRequest::new("Acacia.Editor.Session.Test.Live");
    let live = dispatch_live(&services, route(PACKAGE, "Live"), &request).unwrap();
    assert_eq!(live.value, Some("live".into()));
    assert!(dispatch_live(&services, route(PACKAGE, "SessionOnly"), &request).is_none());
    assert!(dispatch_live(&services, route("acacia-unregistered", "Live"), &request).is_none());
}

#[test]
fn forward_managed_route_redraws_only_on_success_and_preserves_missing_route_detail() {
    let request = EditorHostRequest::new("Acacia.Editor.Session.Test.Tool");

    let ok = MockServices::new(EditorHostResponse::success(Some("done".into())));
    let services: &dyn LiveRouteServices = &ok;
    assert_eq!(
        services
            .forward_managed_route("The test handler", &request, false)
            .value,
        Some("done".into())
    );
    assert_eq!(ok.frames.get(), 0);
    assert_eq!(
        services.forward_managed_route("The test handler", &request, true).value,
        Some("done".into())
    );
    assert_eq!(ok.frames.get(), 1);

    let missing_with_detail = MockServices::new(EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        "nested window capability unavailable",
    ));
    let services: &dyn LiveRouteServices = &missing_with_detail;
    let error = services
        .forward_managed_route("The test handler", &request, true)
        .error
        .unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(
        error.message,
        "The test handler is unavailable: nested window capability unavailable"
    );
    assert_eq!(missing_with_detail.frames.get(), 0);

    let missing_empty = MockServices::new(EditorHostResponse::error(EditorHostErrorKind::MissingRoute, "   "));
    let services: &dyn LiveRouteServices = &missing_empty;
    let error = services
        .forward_managed_route("The test handler", &request, true)
        .error
        .unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "The test handler is unavailable.");
    assert_eq!(missing_empty.frames.get(), 0);

    let invalid = MockServices::new(EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        "bad tile id",
    ));
    let services: &dyn LiveRouteServices = &invalid;
    let error = services
        .forward_managed_route("The test handler", &request, true)
        .error
        .unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert_eq!(error.message, "bad tile id");
    assert_eq!(invalid.frames.get(), 0);
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(super::play_plans::MATCH);
    registry.add(super::play_plans::NAMESAKE);
}

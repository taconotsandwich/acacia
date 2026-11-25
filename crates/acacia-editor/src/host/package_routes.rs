use crate::{session::EditorSession, state::EditorPanelSnapshot};
use acacia_editor_protocol::routes::PackageRoute;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

pub struct PackageRouteHandler {
    pub package: &'static str,
    pub dispatch: fn(&mut EditorSession, PackageRoute, &EditorHostRequest) -> EditorHostResponse,
    pub query: Option<
        fn(&EditorPanelSnapshot, PackageRoute, &EditorHostRequest) -> Option<EditorHostResponse>,
    >,
}

#[linkme::distributed_slice]
pub static PACKAGE_ROUTE_HANDLERS: [PackageRouteHandler];

pub(super) fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    PACKAGE_ROUTE_HANDLERS
        .iter()
        .find(|handler| handler.package == route.package)
        .map_or_else(
            || super::EditorHost::missing_route(&request.api),
            |handler| (handler.dispatch)(session, route, request),
        )
}

pub(super) fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    PACKAGE_ROUTE_HANDLERS
        .iter()
        .find(|handler| handler.package == route.package)
        .and_then(|handler| handler.query)
        .and_then(|query| query(snapshot, route, request))
}

use crate::host::NavBakeRequest;
use crate::session::{EditorJobId, EditorSession};
use crate::state::EditorPanelSnapshot;
use acacia_editor_protocol::routes::PackageRoute;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

pub struct PackageRouteHandler {
    pub package: &'static str,
    pub dispatch: fn(&mut EditorSession, PackageRoute, &EditorHostRequest) -> EditorHostResponse,
    pub query:
        fn(&EditorPanelSnapshot, PackageRoute, &EditorHostRequest) -> Option<EditorHostResponse>,
}

/// The `query` of a package whose routes all mutate: none answers from the
/// snapshot.
pub fn no_query(
    _snapshot: &EditorPanelSnapshot,
    _route: PackageRoute,
    _request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    None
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
        .and_then(|handler| (handler.query)(snapshot, route, request))
}

/// What a running editor offers the package routes it answers beyond the
/// session: background work the host owns. A bare session has none of it,
/// so there those routes go to their package's session handler.
pub trait LiveRouteServices {
    /// Start a navmesh bake in a play child of its own, or `None` once the
    /// editor's background work has shut down.
    fn start_navmesh_bake(&self, bake: NavBakeRequest) -> Option<EditorJobId>;
    /// Ask the managed editor tool query `callback` with `request`: what the
    /// tool answered, or why it could not answer.
    fn managed_tool_query(
        &self,
        callback: &str,
        request: &EditorHostRequest,
    ) -> Result<EditorHostValue, String>;
    /// Render one more viewport frame, for a change the viewport shows.
    fn request_viewport_frame(&self);
    /// Tell the editor code about a change by its event's wire kind. `false`
    /// for a kind no package raises.
    fn raise_event(&self, kind: &str) -> bool;
}

/// A package's routes as a running editor answers them, with its live
/// services. `dispatch` returns `None` for a route the package's session
/// handler answers there too.
pub struct PackageLiveRouteHandler {
    pub package: &'static str,
    pub dispatch:
        fn(&dyn LiveRouteServices, PackageRoute, &EditorHostRequest) -> Option<EditorHostResponse>,
}

#[linkme::distributed_slice]
pub static PACKAGE_LIVE_ROUTE_HANDLERS: [PackageLiveRouteHandler];

/// Answer `route` with a running editor's services, or `None` when no live
/// handler of its package takes it.
pub fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    PACKAGE_LIVE_ROUTE_HANDLERS
        .iter()
        .filter(|handler| handler.package == route.package)
        .find_map(|handler| (handler.dispatch)(services, route, request))
}

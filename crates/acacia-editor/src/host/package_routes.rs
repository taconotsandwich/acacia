use crate::host::values::NavBakeRequest;
use crate::session::{EditorJobId, EditorSession};
use crate::state::EditorPanelSnapshot;
use acacia_editor_protocol::routes::PackageRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

pub struct PackageRouteHandler {
    pub package: &'static str,
    pub dispatch: fn(&mut EditorSession, PackageRoute, &EditorHostRequest) -> EditorHostResponse,
    pub query: fn(&EditorPanelSnapshot, PackageRoute, &EditorHostRequest) -> Option<EditorHostResponse>,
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

pub(super) fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    acacia_editor_protocol::editor_registry()
        .entries::<PackageRouteHandler>()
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
    acacia_editor_protocol::editor_registry()
        .entries::<PackageRouteHandler>()
        .iter()
        .find(|handler| handler.package == route.package)
        .and_then(|handler| (handler.query)(snapshot, route, request))
}

/// Failure running a managed editor tool query through [`LiveRouteServices`].
#[derive(Debug, thiserror::Error)]
pub enum ManagedToolQueryError {
    #[error("{0}")]
    QueryReplyMessage(String),
    #[error("{0}")]
    InvokeTool(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// What a running editor offers the package routes it answers beyond the
/// session: background work the host owns. A bare session has none of it,
/// so there those routes go to their package's session handler.
pub trait LiveRouteServices {
    /// Start a navmesh bake in a play child of its own, or `None` once the
    /// editor's background work has shut down.
    fn start_nav_mesh_bake(&self, bake: NavBakeRequest) -> Option<EditorJobId>;
    /// Ask the managed editor tool query `callback` with `request`: what the
    /// tool answered, or why it could not answer.
    fn managed_tool_query(
        &self,
        callback: &str,
        request: &EditorHostRequest,
    ) -> Result<EditorHostValue, ManagedToolQueryError>;
    /// Render one more viewport frame, for a change the viewport shows.
    fn request_viewport_frame(&self);
    /// Tell the editor code about a change by its event's wire kind. `false`
    /// for a kind no package raises.
    fn raise_event(&self, kind: &str) -> bool;
    /// Inspect the live Viewport's ECS world, returning `true` when one is
    /// loaded and visited. A bare session or host without a loaded viewport
    /// returns `false`.
    fn with_viewport_world(&self, _visit: &mut dyn FnMut(&acacia_ecs::World)) -> bool {
        false
    }
    /// Run `action` with a brief mutable borrow of the editor session,
    /// releasing the borrow before returning so host callbacks can invoke
    /// editor routes without reentering a held borrow. Returns `false` when no
    /// session handle is available.
    fn with_session_mut(&self, _action: &mut dyn FnMut(&mut EditorSession)) -> bool {
        false
    }
}

impl dyn LiveRouteServices + '_ {
    /// Forward a managed-tool query `callback` through `self`, refreshing the
    /// viewport afterwards when `request_frame` is true.
    pub fn query_managed_tool(
        &self,
        callback: &str,
        request: &EditorHostRequest,
        request_frame: bool,
    ) -> EditorHostResponse {
        match self.managed_tool_query(callback, request) {
            Ok(value) => {
                if request_frame {
                    self.request_viewport_frame();
                }
                EditorHostResponse::success(Some(value))
            }
            Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
        }
    }

    /// Raise a package wire event `kind`, optionally requesting a viewport
    /// frame, and acknowledge the notification.
    pub fn notify_tool_event(&self, kind: &str, request_frame: bool) -> EditorHostResponse {
        self.raise_event(kind);
        if request_frame {
            self.request_viewport_frame();
        }
        EditorHostResponse::success(None)
    }
}

/// A package's routes as a running editor answers them, with its live
/// services. `dispatch` returns `None` for a route the package's session
/// handler answers there too.
pub struct PackageLiveRouteHandler {
    pub package: &'static str,
    pub dispatch: fn(&dyn LiveRouteServices, PackageRoute, &EditorHostRequest) -> Option<EditorHostResponse>,
}

/// Answer `route` with a running editor's services, or `None` when no live
/// handler of its package takes it.
pub fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    acacia_editor_protocol::editor_registry()
        .entries::<PackageLiveRouteHandler>()
        .iter()
        .filter(|handler| handler.package == route.package)
        .find_map(|handler| (handler.dispatch)(services, route, request))
}

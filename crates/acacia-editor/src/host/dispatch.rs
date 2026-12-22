use acacia_editor_protocol::routes::{
    LauncherRoute, Route, RouteKind, RouteSpec, closest_routes_hint, route_spec, validate_argument_shape,
};

use crate::session::EditorSession;

use super::{EditorHost, routes};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

impl EditorHost {
    /// Whether this host runs the route on a session. The rest are served by
    /// the editor services, C# editor code, the socket, the command line or the
    /// launcher app.
    pub const fn serves(spec: &RouteSpec) -> bool {
        !matches!(
            spec.route,
            Route::Live(_)
                | Route::ManagedEditor(_)
                | Route::Agentic(_)
                | Route::Project(_)
                | Route::Builtin(_)
                | Route::Launcher(LauncherRoute::LauncherFocus)
        )
    }

    pub fn dispatch(&self, session: &mut EditorSession, request: EditorHostRequest) -> EditorHostResponse {
        let Some(spec) = route_spec(&request.api) else {
            return Self::missing_route(&request.api);
        };
        self.dispatch_spec(session, spec, &request)
    }

    /// Dispatch a validated route.
    ///
    /// A `Query` route is answered from the session's published snapshot and
    /// never reaches [`routes::dispatch`]: the session is only asked to
    /// publish, and [`EditorHost::answer_query`] returns a response rather than
    /// an option, so there is no fallback left to take. Every other route runs
    /// against the session and then publishes, so a query issued after a
    /// command observes that command's effect.
    pub fn dispatch_spec(
        &self,
        session: &mut EditorSession,
        spec: &RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let route = match self.validate_request_spec(spec, request) {
            Ok(route) => route,
            Err(response) => return response,
        };
        if spec.kind == RouteKind::Query {
            return self.answer_query(&session.publish_snapshot(), route, request);
        }
        let response = routes::dispatch(session, route, request);
        session.publish_snapshot();
        response
    }

    /// Run `request` against the session route table, skipping the snapshot
    /// short circuit [`Self::dispatch_spec`] applies to `Query` routes.
    ///
    /// The differential test in `acacia-editor-host` calls this to compare, for
    /// every query route, the answer built from a published snapshot against
    /// the answer the session still produces, so the two cannot drift apart
    /// unnoticed.
    pub fn dispatch_spec_through_session(
        &self,
        session: &mut EditorSession,
        spec: &RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let route = match self.validate_request_spec(spec, request) {
            Ok(route) => route,
            Err(response) => return response,
        };
        routes::dispatch(session, route, request)
    }

    /// Validate a registry-backed host request before a composition root
    /// intercepts its execution to apply visible process or presentation
    /// effects. Every host surface therefore checks the API identity, the
    /// argument shape and that the host serves the route in the same way.
    pub fn validate_request_spec(
        &self,
        spec: &RouteSpec,
        request: &EditorHostRequest,
    ) -> Result<Route, EditorHostResponse> {
        if request.api != spec.api {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Request API '{}' does not match registry spec '{}'.",
                    request.api, spec.api
                ),
            ));
        }
        if let Err(error) = validate_argument_shape(spec, &request.arguments) {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                error.to_string(),
            ));
        }
        if !Self::serves(spec) {
            return Err(Self::missing_route(&request.api));
        }
        Ok(spec.route)
    }

    pub(crate) fn dispatch_json_response(&self, session: &mut EditorSession, request_json: &str) -> EditorHostResponse {
        match acacia_editor_protocol::decode_request(request_json) {
            Ok(request) => self.dispatch(session, request),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {err}"),
            ),
        }
    }

    pub fn dispatch_json(&self, session: &mut EditorSession, request_json: &str) -> String {
        acacia_editor_protocol::encode_response_or_fallback(&self.dispatch_json_response(session, request_json))
    }

    pub fn missing_route(api: &str) -> EditorHostResponse {
        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor host has no route for '{api}'.{}", closest_routes_hint(api)),
        )
    }
}

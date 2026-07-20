use acacia_editor_protocol::routes::{route_spec, validate_argument_shape, HostRoute, RouteSpec};

use crate::session::EditorSession;

use super::{routes, EditorHost};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

impl EditorHost {
    pub fn dispatch(
        &self,
        session: &mut EditorSession,
        request: EditorHostRequest,
    ) -> EditorHostResponse {
        let Some(spec) = route_spec(&request.api) else {
            return Self::missing_route(&request.api);
        };
        self.dispatch_spec(session, spec, &request)
    }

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
        routes::dispatch(session, route, request)
    }

    /// Validate a registry-backed host request before a composition root
    /// intercepts its execution to apply visible process or presentation
    /// effects. Every host surface therefore enforces the same API identity,
    /// argument shape, and host-binding checks.
    pub fn validate_request_spec(
        &self,
        spec: &RouteSpec,
        request: &EditorHostRequest,
    ) -> Result<HostRoute, EditorHostResponse> {
        if request.api != spec.api {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Request API '{}' does not match registry spec '{}'.",
                    request.api, spec.api
                ),
            ));
        }
        if let Err(message) = validate_argument_shape(spec, &request.arguments) {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                message,
            ));
        }
        let Some(route) = spec.binding.host() else {
            return Err(Self::missing_route(&request.api));
        };
        Ok(route)
    }

    pub(crate) fn dispatch_json_response(
        &self,
        session: &mut EditorSession,
        request_json: &str,
    ) -> EditorHostResponse {
        match acacia_editor_protocol::decode_request(request_json) {
            Ok(request) => self.dispatch(session, request),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {err}"),
            ),
        }
    }

    pub fn dispatch_json(&self, session: &mut EditorSession, request_json: &str) -> String {
        acacia_editor_protocol::encode_response_or_fallback(
            &self.dispatch_json_response(session, request_json),
        )
    }

    pub fn missing_route(api: &str) -> EditorHostResponse {
        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor host has no route for '{api}'."),
        )
    }
}

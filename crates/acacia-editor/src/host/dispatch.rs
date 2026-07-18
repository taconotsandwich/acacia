use super::values::response_json;
use super::{
    routes, EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EDITOR_PROTOCOL_V1, EDITOR_ROUTE_SCHEMA_V1,
};

impl EditorHost {
    pub fn supported_routes() -> &'static [&'static str] {
        routes::descriptors::SUPPORTED_ROUTES
    }

    pub fn protocol_version() -> u64 {
        EDITOR_PROTOCOL_V1
    }

    pub fn route_schema_version() -> u64 {
        EDITOR_ROUTE_SCHEMA_V1
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        if request.protocol_version != EDITOR_PROTOCOL_V1 {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Editor protocol version {} is unsupported; expected v1.",
                    request.protocol_version
                ),
            );
        }
        if let Some(response) = routes::headless::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::application::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::authoring::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::build::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::packages::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::world_document::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::launcher::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::assets::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::undo::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::world::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::inspection::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::diagnostics::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::jobs::dispatch(self, &request) {
            return response;
        }

        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor host has no route for '{}'.", request.api),
        )
    }

    pub fn dispatch_json(&mut self, request_json: &str) -> String {
        let response = match serde_json::from_str::<EditorHostRequest>(request_json) {
            Ok(request) => self.dispatch(request),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {err}"),
            ),
        };
        response_json(response)
    }
}

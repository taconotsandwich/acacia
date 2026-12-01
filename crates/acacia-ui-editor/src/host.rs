use acacia_editor::session::EditorSession;
use std::path::Path;

use acacia_project::manifest::ProjectManifest;

use acacia_editor::host::command_response;
use acacia_editor::host::route_args::{optional_string_arg, string_arg};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

const UI_PACKAGE: &str = "acacia-ui";

fn require_ui_package(host: &EditorSession) -> Result<(), EditorHostResponse> {
    let project_path = host.project_path();
    if project_path.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            "No project is open.",
        ));
    }
    let manifest = ProjectManifest::load(Path::new(project_path))
        .map_err(|err| EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string()))?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string()))?;
    if packages.contains(UI_PACKAGE) {
        Ok(())
    } else {
        Err(EditorHostResponse::error(
            EditorHostErrorKind::Validation,
            format!("Engine package '{UI_PACKAGE}' is not enabled."),
        ))
    }
}

use crate::routes::UiRoute;
use crate::session::{CssEditing, UiEditing, UiInspecting};
use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor_protocol::routes::PackageRoute;
use acacia_inspection::InspectionUnavailable;
use acacia_ui_mount::inspection::{UiInspectionQuery, UiStyleInspectionMode};
use uuid::Uuid;
const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-ui",
    dispatch,
    query: |_, _, _| None,
};
fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(route) = UiRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown UI operation '{}'.", route.operation),
        );
    };
    if !matches!(route, UiRoute::SetCssStylesheetField)
        && let Err(response) = require_ui_package(session)
    {
        return response;
    }
    match route {
        UiRoute::CreateDocument => session.assets_create_ui_document_route(request),
        UiRoute::SetCssStylesheetField => session.set_css_stylesheet_field_route(request),
        UiRoute::SetElementField => session.set_ui_document_element_field_route(request),
        UiRoute::SetStylesheetField => session.set_ui_document_stylesheet_field_route(request),
        UiRoute::SetStyleProperty => session.set_ui_document_style_property_route(request),
        UiRoute::InsertElementTemplate => session.insert_ui_document_element_template_route(request),
        UiRoute::PrepareAuthoringIds => session.prepare_ui_document_authoring_ids_route(request),
        UiRoute::LiveDebuggerInspect => session.live_debugger_inspect_route(request),
    }
}
pub(crate) fn create_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    if let Err(response) = require_ui_package(session) {
        return response;
    }
    session.assets_create_ui_document_route(request)
}
trait UiRoutes {
    fn assets_create_ui_document_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn set_ui_document_element_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn set_ui_document_stylesheet_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn set_ui_document_style_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn insert_ui_document_element_template_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn prepare_ui_document_authoring_ids_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn set_css_stylesheet_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn live_debugger_inspect_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
}
impl UiRoutes for EditorSession {
    fn assets_create_ui_document_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.create_ui_document(&name);
        command_response(result, path.map(EditorHostValue::String))
    }

    fn set_ui_document_element_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let element = match string_arg(request, "element") {
            Ok(element) => element,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.set_ui_document_element_field(&asset, &element, &field, &value),
            None,
        )
    }

    fn set_ui_document_stylesheet_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let href = match string_arg(request, "href") {
            Ok(href) => href,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.set_ui_document_stylesheet_field(&asset, &href, &field, &value),
            None,
        )
    }

    fn set_ui_document_style_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let element = match string_arg(request, "element") {
            Ok(element) => element,
            Err(response) => return response,
        };
        let property = match string_arg(request, "property") {
            Ok(property) => property,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.set_ui_document_style_property(&asset, &element, &property, &value),
            None,
        )
    }

    fn insert_ui_document_element_template_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let parent = optional_string_arg(request, "parent").unwrap_or_default();
        let template = match string_arg(request, "template") {
            Ok(template) => template,
            Err(response) => return response,
        };
        let (result, inserted_id) = self.insert_ui_document_template(&asset, &parent, &template);
        command_response(result, inserted_id.map(EditorHostValue::String))
    }

    fn prepare_ui_document_authoring_ids_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        command_response(self.prepare_ui_document_authoring_ids(&asset), None)
    }
    fn set_css_stylesheet_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(self.set_css_stylesheet_field(&asset, &field, &value), None)
    }

    fn live_debugger_inspect_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let query = match parse_live_debugger_query(request) {
            Ok(query) => query,
            Err(response) => return response,
        };
        let payload = match self.inspect_ui_play(&query) {
            Ok(snapshot) => serde_json::json!({
                "status": "ok",
                "session": snapshot.session.to_string(),
                "frame": snapshot.frame,
                "canvases": snapshot.canvases,
            }),
            Err(unavailable) => serde_json::json!({
                "status": "unavailable",
                "reason": unavailable_reason(&unavailable),
                "detail": unavailable.to_string(),
            }),
        };
        EditorHostResponse::success(Some(EditorHostValue::from_json(payload)))
    }
}

fn parse_live_debugger_query(request: &EditorHostRequest) -> Result<UiInspectionQuery, EditorHostResponse> {
    let canvas_entity = match optional_string_arg(request, "canvas") {
        Some(raw) if !raw.trim().is_empty() => Some(Uuid::parse_str(raw.trim()).map_err(|err| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid canvas UUID '{raw}': {err}"),
            )
        })?),
        _ => None,
    };
    let selected_node = match request.arguments.get("node") {
        Some(EditorHostValue::Null) | None => None,
        Some(EditorHostValue::U64(v)) => Some(u32::try_from(*v).map_err(|_| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, "node index out of u32 range.")
        })?),
        Some(EditorHostValue::I64(v)) if *v >= 0 => Some(u32::try_from(*v).map_err(|_| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, "node index out of u32 range.")
        })?),
        Some(_) => {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Argument 'node' must be a non-negative integer.",
            ));
        }
    };
    let selected_element_id = optional_string_arg(request, "elementId")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let style_mode = match optional_string_arg(request, "styleMode").as_deref() {
        None | Some("non_initial") => UiStyleInspectionMode::NonInitial,
        Some("summary") => UiStyleInspectionMode::SummaryOnly,
        Some("all") => UiStyleInspectionMode::All,
        Some(other) => {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Unknown styleMode '{other}'; expected non_initial, summary, or all."),
            ));
        }
    };
    let style_property_filter = optional_string_arg(request, "styleFilter")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let include_hidden = match request.arguments.get("includeHidden") {
        None | Some(EditorHostValue::Null) => true,
        Some(EditorHostValue::Bool(value)) => *value,
        Some(_) => {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Argument 'includeHidden' must be a boolean.",
            ));
        }
    };
    Ok(UiInspectionQuery {
        canvas_entity,
        selected_node,
        selected_element_id,
        style_mode,
        style_property_filter,
        include_hidden,
    })
}

fn unavailable_reason(unavailable: &InspectionUnavailable) -> &'static str {
    match unavailable {
        InspectionUnavailable::Unsupported => "unsupported",
        InspectionUnavailable::NoSession => "no_session",
        InspectionUnavailable::StaleSession { .. } => "stale_session",
        InspectionUnavailable::SessionEnded { .. } => "session_ended",
        InspectionUnavailable::UnknownDomain { .. } => "unknown_domain",
        InspectionUnavailable::ProviderFailed { .. } => "provider_failed",
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}

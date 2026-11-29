use acacia_editor::session::EditorSession;
use std::path::Path;

use acacia_project::manifest::ProjectManifest;

use acacia_editor::host::command_response;
use acacia_editor::host::route_args::{optional_string_arg, string_arg};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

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
use crate::session::{CssEditing, UiEditing};
use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor_protocol::routes::PackageRoute;
const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-ui",
    dispatch,
    query: |_, _, _| None,
};
fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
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
        UiRoute::InsertElementTemplate => {
            session.insert_ui_document_element_template_route(request)
        }
        UiRoute::PrepareAuthoringIds => session.prepare_ui_document_authoring_ids_route(request),
    }
}
pub(crate) fn create_route(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if let Err(response) = require_ui_package(session) {
        return response;
    }
    session.assets_create_ui_document_route(request)
}
trait UiRoutes {
    fn assets_create_ui_document_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn set_ui_document_element_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn set_ui_document_stylesheet_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn set_ui_document_style_property_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn insert_ui_document_element_template_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn prepare_ui_document_authoring_ids_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse;
    fn set_css_stylesheet_field_route(&mut self, request: &EditorHostRequest)
    -> EditorHostResponse;
}
impl UiRoutes for EditorSession {
    fn assets_create_ui_document_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.create_ui_document(&name);
        command_response(result, path.map(EditorHostValue::String))
    }

    fn set_ui_document_element_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    fn set_ui_document_stylesheet_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    fn set_ui_document_style_property_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    fn insert_ui_document_element_template_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    fn prepare_ui_document_authoring_ids_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        command_response(self.prepare_ui_document_authoring_ids(&asset), None)
    }
    fn set_css_stylesheet_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}

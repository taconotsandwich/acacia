use std::path::Path;

use acacia_project::manifest::ProjectManifest;

use crate::host::{
    command_response, optional_string_arg, string_arg, EditorHost, EditorHostErrorKind,
    EditorHostRequest, EditorHostResponse, EditorHostValue,
};

const UI_PACKAGE: &str = "acacia-ui";

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    if is_ui_route(&request.api) {
        if let Err(response) = require_ui_package(host) {
            return Some(response);
        }
    }
    match request.api.as_str() {
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => {
            Some(host.assets_create_ui_document_route(request))
        }
        "Acacia.Editor.UI.UIDocuments.SetElementField" => {
            Some(host.set_ui_document_element_field_route(request))
        }
        "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => {
            Some(host.set_ui_document_stylesheet_field_route(request))
        }
        "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => {
            Some(host.set_ui_document_style_property_route(request))
        }
        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => {
            Some(host.insert_ui_document_element_template_route(request))
        }
        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => {
            Some(host.prepare_ui_document_authoring_ids_route(request))
        }
        _ => None,
    }
}

fn is_ui_route(route: &str) -> bool {
    matches!(
        route,
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument"
            | "Acacia.Editor.UI.UIDocuments.SetElementField"
            | "Acacia.Editor.UI.UIDocuments.SetStylesheetField"
            | "Acacia.Editor.UI.UIDocuments.SetStyleProperty"
            | "Acacia.Editor.UI.UIDocuments.InsertElementTemplate"
            | "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds"
    )
}

fn require_ui_package(host: &EditorHost) -> Result<(), EditorHostResponse> {
    let project_path = host.service.project_path();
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

impl EditorHost {
    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn assets_create_ui_document_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.service.create_ui_document(&name);
        command_response(result, path.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn set_ui_document_element_field_route(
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
            self.service
                .set_ui_document_element_field(&asset, &element, &field, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn set_ui_document_stylesheet_field_route(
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
            self.service
                .set_ui_document_stylesheet_field(&asset, &href, &field, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn set_ui_document_style_property_route(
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
            self.service
                .set_ui_document_style_property(&asset, &element, &property, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn insert_ui_document_element_template_route(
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
        let (result, inserted_id) = self
            .service
            .insert_ui_document_template(&asset, &parent, &template);
        command_response(result, inserted_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn prepare_ui_document_authoring_ids_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        command_response(self.service.prepare_ui_document_authoring_ids(&asset), None)
    }
}

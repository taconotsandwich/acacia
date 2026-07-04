use std::path::PathBuf;

use acacia_project::manifest::ProjectManifest;

use crate::{
    host::{
        launcher_error_response, launcher_project_info_value, launcher_project_result_value,
        launcher_project_status_value, launcher_settings_value, object_field,
        object_string_field, optional_string_arg, project_error_response,
        project_path_from_options, string_arg, EditorHost, EditorHostErrorKind,
        EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::EditorService,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Launcher.Launcher.RecentProjects" => {
            Some(EditorHostResponse::success(Some(EditorHostValue::List(
                host.launcher
                    .recent_projects()
                    .into_iter()
                    .map(launcher_project_info_value)
                    .collect(),
            ))))
        }
        "Acacia.Editor.Launcher.Launcher.Settings" => {
            Some(EditorHostResponse::success(Some(launcher_settings_value())))
        }
        "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => {
            Some(host.validate_project_path_route(request))
        }
        "Acacia.Editor.Launcher.Launcher.OpenProject" => Some(host.open_project_route(request)),
        "Acacia.Editor.Launcher.Launcher.CreateProject" => Some(host.create_project_route(request)),
        "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => {
            Some(host.register_existing_project_route(request))
        }
        "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => {
            Some(host.remove_recent_project_route(request))
        }
        _ => None,
    }
}

impl EditorHost {
    fn open_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let launcher_result = match self.launcher.open_project(&path) {
            Ok(result) => result,
            Err(err) => return launcher_error_response("Open project failed", err),
        };
        match EditorService::open_project(&path) {
            Ok((service, _)) => {
                self.service = service;
                if let Err(err) = self.refresh_component_manifest_for_project(&PathBuf::from(&path))
                {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!("Open project failed to resolve component manifest: {err}"),
                    );
                }
                EditorHostResponse::success(
                    launcher_result.project.map(launcher_project_info_value),
                )
            }
            Err(err) => project_error_response("Open project failed", err),
        }
    }

    fn create_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path").or_else(|_| project_path_from_options(request))
        {
            Ok(path) => path,
            Err(response) => return response,
        };
        let template_id = template_id_arg(request);
        let launcher_result = match self.launcher.create_project(&path, template_id) {
            Ok(result) => result,
            Err(err) => return launcher_error_response("Create project failed", err),
        };
        match EditorService::open_project(&path) {
            Ok((service, _)) => {
                self.service = service;
                if let Err(err) = self.refresh_component_manifest_for_project(&PathBuf::from(&path))
                {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!("Create project failed to resolve component manifest: {err}"),
                    );
                }
                EditorHostResponse::success(Some(launcher_project_result_value(launcher_result)))
            }
            Err(err) => project_error_response("Create project failed", err),
        }
    }

    fn validate_project_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let status = self.launcher.validate_project_path(&path);
        let (name, version) = ProjectManifest::load(&PathBuf::from(&path))
            .map(|manifest| (manifest.project.name, manifest.engine.version))
            .unwrap_or_else(|_| (String::new(), String::new()));
        EditorHostResponse::success(Some(launcher_project_status_value(status, name, version)))
    }

    fn register_existing_project_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        match self.launcher.register_existing_project(&path) {
            Ok(result) => {
                EditorHostResponse::success(result.project.map(launcher_project_info_value))
            }
            Err(err) => launcher_error_response("Register project failed", err),
        }
    }

    fn remove_recent_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        match self.launcher.remove_recent_project(&path) {
            Ok(_) => EditorHostResponse::success(None),
            Err(err) => launcher_error_response("Remove recent project failed", err),
        }
    }
}

/// Extract the requested new-project template id from either the flat
/// `template` argument or `options.templateId` (the shape the C#
/// `NewProjectOptions` record sends). An empty string or "default" resolve to
/// `None`, which the scaffold layer treats as its default template; any other
/// value is passed through unchanged so an unknown id surfaces as a proper
/// create-project error instead of being silently coerced to a default.
fn template_id_arg(request: &EditorHostRequest) -> Option<String> {
    let raw = optional_string_arg(request, "template").or_else(|| {
        request
            .arguments
            .get("options")
            .and_then(object_field)
            .and_then(|options| object_string_field(options, "templateId"))
    })?;
    if raw.is_empty() || raw == "default" {
        None
    } else {
        Some(raw)
    }
}

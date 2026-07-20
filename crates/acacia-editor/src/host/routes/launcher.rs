use acacia_editor_protocol::{
    routes::LauncherRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

use std::path::PathBuf;

use acacia_project::manifest::ProjectManifest;

use crate::{
    host::{
        launcher_error_response, launcher_project_info_value, launcher_project_status_value,
        launcher_settings_value, string_arg, LauncherProjectCommand,
    },
    session::EditorSession,
};

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: LauncherRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        LauncherRoute::LauncherLauncherRecentProjects => {
            EditorHostResponse::success(Some(EditorHostValue::List(
                session
                    .recent_projects()
                    .into_iter()
                    .map(launcher_project_info_value)
                    .collect(),
            )))
        }
        LauncherRoute::LauncherLauncherSettings => {
            EditorHostResponse::success(Some(launcher_settings_value()))
        }
        LauncherRoute::LauncherLauncherValidateProjectPath => {
            session.validate_project_path_route(request)
        }
        LauncherRoute::LauncherLauncherOpenProject
        | LauncherRoute::LauncherLauncherCreateProject => {
            session.launcher_project_command_route(route, request)
        }
        LauncherRoute::LauncherLauncherRegisterExistingProject => {
            session.register_existing_project_route(request)
        }
        LauncherRoute::LauncherLauncherRemoveRecentProject => {
            session.remove_recent_project_route(request)
        }
    }
}

impl EditorSession {
    fn launcher_project_command_route(
        &mut self,
        route: LauncherRoute,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let command = match LauncherProjectCommand::parse(route, request) {
            Ok(command) => command,
            Err(response) => return response,
        };
        match &command {
            LauncherProjectCommand::Open { path } => {
                let replacement = match self.prepare_project_replacement(path) {
                    Ok(replacement) => replacement,
                    Err(error) => {
                        return command.failure_response(EditorHostErrorKind::State, error)
                    }
                };
                let result = match self.record_opened_project(path) {
                    Ok(result) => result,
                    Err(error) => return command.service_error_response(error),
                };
                self.commit_project_replacement(replacement);
                command.success_response(result)
            }
            LauncherProjectCommand::Create { path, template_id } => {
                let replacement =
                    match self.prepare_created_project_replacement(path, template_id.clone()) {
                        Ok(replacement) => replacement,
                        Err(error) => {
                            return command.failure_response(EditorHostErrorKind::State, error)
                        }
                    };
                let result = match self.record_created_project(path) {
                    Ok(result) => result,
                    Err(error) => {
                        if let Err(cleanup) = replacement.rollback_created_project() {
                            return command.failure_response(
                                EditorHostErrorKind::Io,
                                format!("{error}; rollback also failed: {cleanup}"),
                            );
                        }
                        return command.service_error_response(error);
                    }
                };
                self.commit_project_replacement(replacement);
                command.success_response(result)
            }
        }
    }

    fn validate_project_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let status = self.validate_recent_project(&path);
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
        match self.register_existing_project(&path) {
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
        match self.remove_recent_project(&path) {
            Ok(_) => EditorHostResponse::success(None),
            Err(err) => launcher_error_response("Remove recent project failed", err),
        }
    }
}

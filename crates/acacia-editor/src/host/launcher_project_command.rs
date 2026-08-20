use std::path::PathBuf;

use acacia_editor_protocol::routes::LauncherRoute;

use crate::recent::{LauncherProjectResult, LauncherServiceError};

use super::values::{launcher_project_info_value, launcher_project_result_value};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

/// Canonical launcher command shared by headless hosts and visible editor shells.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LauncherProjectCommand {
    Open {
        path: PathBuf,
    },
    Create {
        path: PathBuf,
        template_id: Option<String>,
    },
}

impl LauncherProjectCommand {
    pub fn parse(
        route: LauncherRoute,
        request: &EditorHostRequest,
    ) -> Result<Self, EditorHostResponse> {
        match route {
            LauncherRoute::LauncherLauncherOpenProject => {
                let path = required_path(request)?;
                Ok(Self::Open { path })
            }
            LauncherRoute::LauncherLauncherCreateProject => {
                let options = create_options(request)?;
                let template_id = optional_template_id(request, options)?;
                let path = match request.arguments.get("path") {
                    Some(EditorHostValue::String(path)) => PathBuf::from(path),
                    Some(_) => return Err(invalid_string_argument(request, "path")),
                    None => path_from_options(request, options)?,
                };
                Ok(Self::Create { path, template_id })
            }
            _ => Err(EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Route '{}' is not a launcher project command.", request.api),
            )),
        }
    }

    pub fn success_response(&self, result: LauncherProjectResult) -> EditorHostResponse {
        match self {
            Self::Open { .. } => {
                EditorHostResponse::success(result.project.map(launcher_project_info_value))
            }
            Self::Create { .. } => {
                EditorHostResponse::success(Some(launcher_project_result_value(result)))
            }
        }
    }

    pub fn service_error_response(&self, error: LauncherServiceError) -> EditorHostResponse {
        let kind = match error {
            LauncherServiceError::EmptyPath | LauncherServiceError::InvalidPath(_) => {
                EditorHostErrorKind::Validation
            }
            LauncherServiceError::Project(_) | LauncherServiceError::Manifest(_) => {
                EditorHostErrorKind::Project
            }
            LauncherServiceError::Io(_) => EditorHostErrorKind::Io,
        };
        self.failure_response(kind, error)
    }

    pub fn failure_response(
        &self,
        kind: EditorHostErrorKind,
        error: impl std::fmt::Display,
    ) -> EditorHostResponse {
        EditorHostResponse::error(kind, format!("{} failed: {error}", self.operation_name()))
    }

    fn operation_name(&self) -> &'static str {
        match self {
            Self::Open { .. } => "Open project",
            Self::Create { .. } => "Create project",
        }
    }
}

fn required_path(request: &EditorHostRequest) -> Result<PathBuf, EditorHostResponse> {
    match request.arguments.get("path") {
        Some(EditorHostValue::String(path)) => Ok(PathBuf::from(path)),
        _ => Err(invalid_string_argument(request, "path")),
    }
}

fn create_options(
    request: &EditorHostRequest,
) -> Result<Option<&std::collections::BTreeMap<String, EditorHostValue>>, EditorHostResponse> {
    match request.arguments.get("options") {
        Some(EditorHostValue::Object(options)) => Ok(Some(options)),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires 'options' to be an object.",
                request.api
            ),
        )),
        None => Ok(None),
    }
}

fn optional_template_id(
    request: &EditorHostRequest,
    options: Option<&std::collections::BTreeMap<String, EditorHostValue>>,
) -> Result<Option<String>, EditorHostResponse> {
    match options.and_then(|options| options.get("templateId")) {
        Some(EditorHostValue::String(template_id)) => Ok(Some(template_id.clone())),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires options.templateId to be a string.",
                request.api
            ),
        )),
        None => Ok(None),
    }
}

fn path_from_options(
    request: &EditorHostRequest,
    options: Option<&std::collections::BTreeMap<String, EditorHostValue>>,
) -> Result<PathBuf, EditorHostResponse> {
    let Some(options) = options else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string argument 'path' or object argument 'options'.",
                request.api
            ),
        ));
    };
    let Some(EditorHostValue::String(name)) = options.get("name") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.name.", request.api),
        ));
    };
    let Some(EditorHostValue::String(location)) = options.get("location") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.location.", request.api),
        ));
    };
    Ok(PathBuf::from(location).join(name))
}

fn invalid_string_argument(request: &EditorHostRequest, name: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        format!("Route '{}' requires string argument '{name}'.", request.api),
    )
}

#[cfg(test)]
#[path = "../tests/host/launcher_project_command/mod.rs"]
mod tests;

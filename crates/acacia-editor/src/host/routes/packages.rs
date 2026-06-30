use std::path::PathBuf;

use acacia_engine_packages::{
    catalog, resolve_engine_packages, EnginePackageDomain, EnginePackageKind,
};
use acacia_project::manifest::ProjectManifest;

use crate::host::{
    list_string_arg, object, write_engine_packages, EditorHost, EditorHostErrorKind,
    EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Packages.EnginePackages.GetPackages" => {
            Some(host.get_engine_packages_route())
        }
        "Acacia.Editor.Packages.EnginePackages.SetEnabled" => {
            Some(host.set_engine_packages_route(request))
        }
        _ => None,
    }
}

impl EditorHost {
    fn get_engine_packages_route(&mut self) -> EditorHostResponse {
        let project_root = PathBuf::from(self.service.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        let manifest = match ProjectManifest::load(&project_root) {
            Ok(manifest) => manifest,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to load project manifest: {err}"),
                );
            }
        };
        let packages = match manifest.resolve_engine_packages() {
            Ok(packages) => packages,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to resolve engine packages: {err}"),
                );
            }
        };

        let requested = packages
            .requested()
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect::<Vec<_>>();
        let enabled = packages
            .enabled()
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect::<Vec<_>>();
        let package_values = catalog()
            .iter()
            .filter(|package| package.domain != EnginePackageDomain::Editor)
            .map(|package| {
                object([
                    ("id", package.id.to_string().into()),
                    ("displayName", package.display_name.to_string().into()),
                    ("description", package.description.to_string().into()),
                    (
                        "required",
                        (package.kind == EnginePackageKind::Required).into(),
                    ),
                    (
                        "requested",
                        packages
                            .requested()
                            .iter()
                            .any(|id| id == package.id)
                            .into(),
                    ),
                    ("enabled", packages.contains(package.id).into()),
                    (
                        "requires",
                        EditorHostValue::List(
                            package
                                .requires
                                .iter()
                                .map(|id| (*id).to_string().into())
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect::<Vec<_>>();

        EditorHostResponse::success(Some(object([
            ("requested", EditorHostValue::List(requested)),
            ("enabled", EditorHostValue::List(enabled)),
            ("packages", EditorHostValue::List(package_values)),
        ])))
    }

    fn set_engine_packages_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let requested = match list_string_arg(request, "enabled") {
            Ok(requested) => requested,
            Err(response) => return response,
        };
        let resolved = match resolve_engine_packages(requested.iter().map(String::as_str)) {
            Ok(resolved) => resolved,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    err.to_string(),
                );
            }
        };
        let project_root = PathBuf::from(self.service.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        if let Err(err) = ProjectManifest::load(&project_root) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to load project manifest: {err}"),
            );
        }
        if let Err(err) = write_engine_packages(&project_root, resolved.requested()) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to write engine packages: {err}"),
            );
        }
        if let Err(err) = self.refresh_component_manifest_for_project(&project_root) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to refresh component manifest: {err}"),
            );
        }
        EditorHostResponse::success(Some(object([
            (
                "requested",
                EditorHostValue::List(
                    resolved
                        .requested()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
            (
                "enabled",
                EditorHostValue::List(
                    resolved
                        .enabled()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
        ])))
    }
}

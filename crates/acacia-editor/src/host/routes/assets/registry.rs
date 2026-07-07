use acacia_asset::PlatformProfile;
use acacia_project::manifest::ProjectManifest;

use crate::host::{
    importer_descriptor_value, EditorHost, EditorHostErrorKind, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => {
            Some(importer_registry_route(host))
        }
        _ => None,
    }
}

pub(super) fn importer_registry_route(host: &EditorHost) -> EditorHostResponse {
    let project_path = host.service.project_path();
    if project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    let manifest = match ProjectManifest::load(std::path::Path::new(project_path)) {
        Ok(manifest) => manifest,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    let packages = match manifest.resolve_engine_packages() {
        Ok(packages) => packages,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        acacia_import::ImporterRegistry::with_profile_and_filter(
            PlatformProfile::default(),
            |package| packages.contains(package),
        )
        .descriptors()
        .into_iter()
        .map(importer_descriptor_value)
        .collect(),
    )))
}

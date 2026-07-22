use crate::session::EditorSession;
use acacia_asset::PlatformProfile;
use acacia_import::{project_importer_registry, HostPluginRole};
use acacia_project::manifest::ProjectManifest;

use crate::host::importer_descriptor_value;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

pub(super) fn importer_registry_route(host: &EditorSession) -> EditorHostResponse {
    let project_path = host.project_path();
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
    let registry = match project_importer_registry(
        std::path::Path::new(project_path),
        &manifest,
        PlatformProfile::default(),
        HostPluginRole::Client,
        |package| packages.contains(package),
    ) {
        Ok(registry) => registry,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        registry
            .descriptors()
            .into_iter()
            .map(importer_descriptor_value)
            .collect(),
    )))
}

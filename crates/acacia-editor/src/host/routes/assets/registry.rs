use crate::session::EditorSession;
use acacia_asset::ImportTarget;
use acacia_import::HostPluginRole;

use crate::host::importer_descriptor_value;
use crate::project::importer_registry_for_project_target;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

pub(super) fn importer_registry_route(host: &EditorSession) -> EditorHostResponse {
    let project_path = host.project_path();
    if project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    let target = ImportTarget::default();
    let registry = match importer_registry_for_project_target(
        std::path::Path::new(project_path),
        HostPluginRole::Client,
        &target,
    ) {
        Ok(registry) => registry,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        registry
            .catalog()
            .importers()
            .iter()
            .map(|entry| importer_descriptor_value(entry.metadata().clone()))
            .collect(),
    )))
}

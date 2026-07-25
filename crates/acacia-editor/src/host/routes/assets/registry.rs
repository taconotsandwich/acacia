use crate::session::EditorSession;

use crate::host::importer_descriptor_value;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

pub(super) fn importer_registry_route(host: &EditorSession) -> EditorHostResponse {
    let project_path = host.project_path();
    if project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    let catalog = match host
        .project_import_service()
        .and_then(|service| service.catalog_snapshot().map_err(Into::into))
    {
        Ok(catalog) => catalog,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        catalog
            .importers()
            .iter()
            .map(|entry| importer_descriptor_value(entry.metadata().clone()))
            .collect(),
    )))
}

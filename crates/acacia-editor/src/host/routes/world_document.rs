use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::WorldDocumentRoute,
};

use crate::{
    host::{
        command_response, no_world_document_response, optional_string_arg,
        queries::world as snapshot_queries, string_arg,
    },
    session::EditorCommandStatus,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: WorldDocumentRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        WorldDocumentRoute::WorldWorldDocumentCurrent => {
            snapshot_queries::document_current(&host.snapshot())
        }
        WorldDocumentRoute::WorldWorldDocumentNew => host.world_new_route(request),
        WorldDocumentRoute::WorldWorldDocumentOpen => host.world_open_route(request),
        WorldDocumentRoute::WorldWorldDocumentSave => host.world_save_route(request),
        WorldDocumentRoute::WorldWorldDocumentSaveAs => host.world_save_as_route(request),
        WorldDocumentRoute::WorldWorldDocumentClose => host.world_close_route(request),
        WorldDocumentRoute::WorldWorldDocumentPath => {
            snapshot_queries::document_path(&host.snapshot(), request)
        }
        WorldDocumentRoute::WorldWorldDocumentName => {
            snapshot_queries::document_name(&host.snapshot(), request)
        }
        WorldDocumentRoute::WorldWorldDocumentIsDirty => {
            snapshot_queries::document_is_dirty(&host.snapshot(), request)
        }
        WorldDocumentRoute::WorldWorldDocumentRoots => {
            snapshot_queries::document_roots(&host.snapshot(), request)
        }
    }
}

impl EditorSession {
    fn world_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = optional_string_arg(request, "path");
        let result = self.new_world(path);
        let value = if result.status != EditorCommandStatus::Failed {
            snapshot_queries::current_world_document_value(&self.snapshot())
        } else {
            None
        };
        command_response(result, value)
    }

    fn world_open_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let result = self.open_world(&path);
        let value = if result.status != EditorCommandStatus::Failed {
            snapshot_queries::current_world_document_value(&self.snapshot())
        } else {
            None
        };
        command_response(result, value)
    }

    fn world_save_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        command_response(self.save_world(), None)
    }

    fn world_save_as_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(self.save_world_as(&path), None)
    }

    fn world_close_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        command_response(self.close_world_document(), None)
    }

    fn validate_world_document_id_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<(), EditorHostResponse> {
        let id = string_arg(request, "id")?;
        let Some(current_id) = self.world_document_id() else {
            return Err(no_world_document_response());
        };
        if id == current_id {
            Ok(())
        } else {
            Err(EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("World document '{id}' is not the active world document '{current_id}'."),
            ))
        }
    }
}

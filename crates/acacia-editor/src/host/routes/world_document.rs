use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::WorldDocumentRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

use crate::{
    host::{command_response, no_world_document_response, object, optional_string_arg, string_arg},
    session::EditorCommandStatus,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: WorldDocumentRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        WorldDocumentRoute::WorldWorldDocumentCurrent => EditorHostResponse::success(Some(
            host.current_world_document_value()
                .unwrap_or(EditorHostValue::Null),
        )),
        WorldDocumentRoute::WorldWorldDocumentNew => host.world_new_route(request),
        WorldDocumentRoute::WorldWorldDocumentOpen => host.world_open_route(request),
        WorldDocumentRoute::WorldWorldDocumentSave => host.world_save_route(request),
        WorldDocumentRoute::WorldWorldDocumentSaveAs => host.world_save_as_route(request),
        WorldDocumentRoute::WorldWorldDocumentClose => host.world_close_route(request),
        WorldDocumentRoute::WorldWorldDocumentPath => host.world_document_path_route(request),
        WorldDocumentRoute::WorldWorldDocumentName => host.world_document_name_route(request),
        WorldDocumentRoute::WorldWorldDocumentIsDirty => {
            host.world_document_is_dirty_route(request)
        }
        WorldDocumentRoute::WorldWorldDocumentRoots => host.world_document_roots_route(request),
    }
}

impl EditorSession {
    fn world_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = optional_string_arg(request, "path");
        let result = self.new_world(path);
        let value = if result.status != EditorCommandStatus::Failed {
            self.current_world_document_value()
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
            self.current_world_document_value()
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

    fn world_document_path_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(path) = self.world_document_path() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(path.to_string().into()))
    }

    fn world_document_name_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(name) = self.world_document_name() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(name.to_string().into()))
    }

    fn world_document_is_dirty_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        EditorHostResponse::success(Some(self.snapshot().is_world_dirty.into()))
    }

    fn world_document_roots_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let roots = self
            .snapshot()
            .nodes
            .into_iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| EditorHostValue::String(node.id))
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(roots)))
    }

    fn current_world_document_value(&self) -> Option<EditorHostValue> {
        let id = self.world_document_id()?.to_string();
        let path = self.world_document_path()?.to_string();
        let name = self.world_document_name()?.to_string();
        Some(object([
            ("id", id.into()),
            ("path", path.into()),
            ("name", name.into()),
        ]))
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

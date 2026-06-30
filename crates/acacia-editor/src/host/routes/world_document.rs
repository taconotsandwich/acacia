use crate::{
    host::{
        command_response, no_world_document_response, object, optional_string_arg, string_arg,
        EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::EditorCommandStatus,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.World.WorldDocument.Current" => Some(EditorHostResponse::success(Some(
            host.current_world_document_value()
                .unwrap_or(EditorHostValue::Null),
        ))),
        "Acacia.Editor.World.WorldDocument.New" => Some(host.world_new_route(request)),
        "Acacia.Editor.World.WorldDocument.Open" => Some(host.world_open_route(request)),
        "Acacia.Editor.World.WorldDocument.Save" => Some(host.world_save_route(request)),
        "Acacia.Editor.World.WorldDocument.SaveAs" => Some(host.world_save_as_route(request)),
        "Acacia.Editor.World.WorldDocument.Close" => Some(host.world_close_route(request)),
        "Acacia.Editor.World.WorldDocument.Path" => Some(host.world_document_path_route(request)),
        "Acacia.Editor.World.WorldDocument.Name" => Some(host.world_document_name_route(request)),
        "Acacia.Editor.World.WorldDocument.IsDirty" => {
            Some(host.world_document_is_dirty_route(request))
        }
        "Acacia.Editor.World.WorldDocument.Roots" => Some(host.world_document_roots_route(request)),
        _ => None,
    }
}

impl EditorHost {
    fn world_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = optional_string_arg(request, "path");
        let result = self.service.new_world(path);
        let value = if result.status != EditorCommandStatus::Failed && request.expects_result {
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
        let result = self.service.open_world(&path);
        let value = if result.status != EditorCommandStatus::Failed && request.expects_result {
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
        command_response(self.service.save_world(), None)
    }

    fn world_save_as_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(self.service.save_world_as(&path), None)
    }

    fn world_close_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        command_response(self.service.close_world_document(), None)
    }

    fn world_document_path_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(path) = self.service.world_document_path() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(path.to_string().into()))
    }

    fn world_document_name_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(name) = self.service.world_document_name() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(name.to_string().into()))
    }

    fn world_document_is_dirty_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        EditorHostResponse::success(Some(self.service.snapshot().is_world_dirty.into()))
    }

    fn world_document_roots_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let roots = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| EditorHostValue::String(node.id))
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(roots)))
    }

    fn current_world_document_value(&self) -> Option<EditorHostValue> {
        let id = self.service.world_document_id()?.to_string();
        let path = self.service.world_document_path()?.to_string();
        let name = self.service.world_document_name()?.to_string();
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
        let Some(current_id) = self.service.world_document_id() else {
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

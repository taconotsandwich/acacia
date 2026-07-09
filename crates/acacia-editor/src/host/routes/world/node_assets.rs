use crate::host::{
    command_response, optional_string_arg, string_arg, EditorHost, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

impl EditorHost {
    pub(super) fn node_asset_instantiate_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_asset_path = match string_arg(request, "nodeAssetPath") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let parent = optional_string_arg(request, "parent");
        match self
            .service
            .instantiate_node_asset(&node_asset_path, parent)
        {
            Ok(id) => EditorHostResponse::success(Some(EditorHostValue::String(id))),
            Err(result) => command_response(result, None),
        }
    }

    pub(super) fn node_asset_create_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.service.create_node_asset(&node_id, &name);
        command_response(result, path.map(EditorHostValue::String))
    }
}

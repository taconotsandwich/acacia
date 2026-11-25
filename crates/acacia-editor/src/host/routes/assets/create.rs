#[cfg(feature = "editor-package-acacia-rendering")]
use crate::host::optional_color_arg;
use crate::host::{command_response, string_arg};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

impl EditorSession {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(super) fn assets_create_primitive_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let shape = match string_arg(request, "shape") {
            Ok(shape) => shape,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.create_primitive_mesh(&shape, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-rendering")]
    pub(super) fn assets_create_material_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let base_color = match optional_color_arg(request, "baseColor") {
            Ok(color) => color.unwrap_or([1.0, 1.0, 1.0, 1.0]),
            Err(response) => return response,
        };
        let (result, asset_id) = self.create_material(&name, base_color);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    pub(super) fn assets_create_data_asset_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let type_name = match string_arg(request, "typeName") {
            Ok(type_name) => type_name,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.create_data_asset(&type_name, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }
}

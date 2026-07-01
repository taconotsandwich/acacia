#[cfg(feature = "editor-package-acacia-render")]
use crate::host::optional_color_arg;
#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-timeline"
))]
use crate::host::request_number;
use crate::host::{
    command_response, string_arg, EditorHost, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => {
            Some(host.assets_create_primitive_route(request))
        }
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => {
            Some(host.assets_create_material_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => {
            Some(host.assets_create_data_asset_route(request))
        }
        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => {
            Some(host.assets_create_animation_clip_route(request))
        }
        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => {
            Some(host.assets_create_timeline_route(request))
        }
        _ => None,
    }
}

impl EditorHost {
    #[cfg(feature = "editor-package-acacia-render3d")]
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
        let (result, asset_id) = self.service.create_primitive_mesh(&shape, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-render")]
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
        let (result, asset_id) = self.service.create_material(&name, base_color);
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
        let (result, asset_id) = self.service.create_data_asset(&type_name, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-animation")]
    pub(super) fn assets_create_animation_clip_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let duration = request_number(request, "duration").unwrap_or(1.0) as f32;
        let sample_rate = request_number(request, "sampleRate").unwrap_or(30.0) as f32;
        let (result, path) = self
            .service
            .create_animation_clip(&name, duration, sample_rate);
        command_response(result, path.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(super) fn assets_create_timeline_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let duration = request_number(request, "duration").unwrap_or(5.0) as f32;
        let (result, path) = self.service.create_timeline(&name, duration);
        command_response(result, path.map(EditorHostValue::String))
    }
}

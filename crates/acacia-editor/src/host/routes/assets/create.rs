#[cfg(feature = "editor-package-acacia-rendering")]
use crate::host::optional_color_arg;
#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-timeline"
))]
use crate::host::request_number;
use crate::host::{command_response, string_arg};
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::package::{NEW_ASSETS, NewAssetProvider};
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::session::EditorCommandResult;
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

/// A timeline from the asset browser, or from its create route.
#[cfg(feature = "editor-package-acacia-timeline")]
#[linkme::distributed_slice(NEW_ASSETS)]
static NEW_TIMELINE: NewAssetProvider = NewAssetProvider {
    package: "acacia-timeline",
    kind: "timeline",
    create: create_timeline,
    create_route: EditorSession::assets_create_timeline_route,
};

#[cfg(feature = "editor-package-acacia-timeline")]
fn create_timeline(
    session: &mut EditorSession,
    name: &str,
) -> (EditorCommandResult, Option<String>) {
    session.create_timeline(name, 5.0)
}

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

    #[cfg(feature = "editor-package-acacia-animation3d")]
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
        let (result, path) = self.create_animation_clip(&name, duration, sample_rate);
        command_response(result, path.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    fn assets_create_timeline_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let duration = request_number(request, "duration").unwrap_or(5.0) as f32;
        let (result, path) = self.create_timeline(&name, duration);
        command_response(result, path.map(EditorHostValue::String))
    }
}

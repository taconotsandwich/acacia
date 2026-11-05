use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::host::{command_response, string_arg};
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    pub(super) fn write_asset_bytes_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let encoded = match string_arg(request, "bytes") {
            Ok(encoded) => encoded,
            Err(response) => return response,
        };
        let undo_label = match string_arg(request, "undoLabel") {
            Ok(undo_label) => undo_label,
            Err(response) => return response,
        };
        let bytes = match BASE64.decode(encoded) {
            Ok(bytes) => bytes,
            Err(error) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' argument 'bytes' is not base64: {error}.",
                        request.api
                    ),
                );
            }
        };
        let (result, asset_id) = self.write_asset_bytes(&path, &bytes, &undo_label);
        command_response(
            result,
            asset_id.map(|id| EditorHostValue::String(id.to_string())),
        )
    }
}

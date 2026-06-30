use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue};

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

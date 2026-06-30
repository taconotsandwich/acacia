use crate::host::{
    command_response, job_value, EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Service.Jobs.EnqueueImportAsset" => {
            Some(host.enqueue_import_asset_job_route(request))
        }
        "Acacia.Editor.Service.Jobs.RunNext" => {
            Some(command_response(host.service.run_next_job(), None))
        }
        "Acacia.Editor.Service.Jobs.Run" => Some(host.run_job_route(request)),
        "Acacia.Editor.Service.Jobs.List" => Some(EditorHostResponse::success(Some(
            EditorHostValue::List(host.service.jobs().into_iter().map(job_value).collect()),
        ))),
        _ => None,
    }
}

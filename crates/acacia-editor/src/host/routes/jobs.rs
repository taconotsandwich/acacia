use crate::{
    host::{
        command_response, job_value, optional_string_arg, string_arg, u64_arg, EditorHost,
        EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::{EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest},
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

impl EditorHost {
    fn enqueue_import_asset_job_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let label =
            optional_string_arg(request, "label").unwrap_or_else(|| format!("Import {path}"));
        let id = self.service.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::ImportAssets, label)
                .with_operation(EditorJobOperation::ImportAsset(path)),
        );
        EditorHostResponse::success(Some(id.as_u64().into()))
    }

    fn run_job_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match u64_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.service.run_job(EditorJobId::from_u64(id)), None)
    }
}

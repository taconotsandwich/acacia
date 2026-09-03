use crate::session::EditorSession;
use acacia_editor_protocol::{routes::JobsRoute, EditorHostRequest, EditorHostResponse};

use crate::{
    host::{
        command_response, optional_string_arg, queries::session as snapshot_queries, string_arg,
        u64_arg,
    },
    session::{EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: JobsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        JobsRoute::SessionJobsEnqueueImportAsset => host.enqueue_import_asset_job_route(request),
        JobsRoute::SessionJobsRunNext => command_response(host.run_next_job(), None),
        JobsRoute::SessionJobsRun => host.run_job_route(request),
        JobsRoute::SessionJobsList => snapshot_queries::session_jobs(&host.snapshot()),
    }
}

impl EditorSession {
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
        let id = self.enqueue_job_request(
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
        command_response(self.run_job(EditorJobId::from_u64(id)), None)
    }
}

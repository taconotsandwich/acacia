use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::JobsRoute};

use crate::{
    host::{command_response, queries::session as snapshot_queries, u64_arg},
    session::EditorJobId,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: JobsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        JobsRoute::SessionJobsRunNext => command_response(host.run_next_job(), None),
        JobsRoute::SessionJobsRun => host.run_job_route(request),
        JobsRoute::SessionJobsList => snapshot_queries::session_jobs(&host.snapshot()),
    }
}

impl EditorSession {
    fn run_job_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match u64_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.run_job(EditorJobId::from_u64(id)), None)
    }
}

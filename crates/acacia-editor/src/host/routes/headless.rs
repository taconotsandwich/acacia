use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::HeadlessRoute};

use crate::host::queries::session as snapshot_queries;

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: HeadlessRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        HeadlessRoute::HeadlessSnapshot => snapshot_queries::snapshot_route(&host.snapshot()),
        HeadlessRoute::HeadlessDescribeRoute => snapshot_queries::describe_route(request),
        HeadlessRoute::HeadlessDescribeRoutes => snapshot_queries::describe_routes(),
    }
}

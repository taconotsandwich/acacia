use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostResponse, routes::HeadlessRoute};

use crate::host::queries::session as snapshot_queries;

pub(in crate::host) fn dispatch(host: &mut EditorSession, route: HeadlessRoute) -> EditorHostResponse {
    match route {
        HeadlessRoute::HeadlessSnapshot => snapshot_queries::snapshot_route(&host.snapshot()),
    }
}

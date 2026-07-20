use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::{route_spec, route_specs, HeadlessRoute},
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::host::{snapshot_value, string_arg};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: HeadlessRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        HeadlessRoute::HeadlessSnapshot => {
            EditorHostResponse::success(Some(snapshot_value(&host.snapshot())))
        }
        HeadlessRoute::HeadlessDescribeRoute => describe_route_route(request),
        HeadlessRoute::HeadlessDescribeRoutes => {
            let descriptors = route_specs()
                .copied()
                .map(acacia_editor_protocol::routes::RouteSpec::descriptor)
                .collect::<Vec<_>>();
            EditorHostResponse::success(Some(EditorHostValue::List(descriptors)))
        }
    }
}

fn describe_route_route(request: &EditorHostRequest) -> EditorHostResponse {
    let api = match string_arg(request, "api") {
        Ok(api) => api,
        Err(response) => return response,
    };
    match route_spec(&api) {
        Some(spec) => EditorHostResponse::success(Some((*spec).descriptor())),
        None => EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor registry has no route spec for '{api}'."),
        ),
    }
}

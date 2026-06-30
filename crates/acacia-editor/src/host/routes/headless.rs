use crate::host::{
    routes::descriptors::{
        route_descriptor_value, validate_route_descriptor_contract, SUPPORTED_ROUTES,
    },
    snapshot_value, EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Headless.Snapshot" => Some(EditorHostResponse::success(Some(
            snapshot_value(&host.service.snapshot()),
        ))),
        "Acacia.Editor.Headless.DescribeRoute" => Some(host.describe_route_route(request)),
        "Acacia.Editor.Headless.DescribeRoutes" => {
            let descriptors = SUPPORTED_ROUTES
                .iter()
                .filter_map(|route| route_descriptor_value(route))
                .collect::<Vec<_>>();
            debug_assert!(
                validate_route_descriptor_contract(&descriptors).is_ok(),
                "built-in route descriptors violate the route contract"
            );
            Some(EditorHostResponse::success(Some(EditorHostValue::List(
                descriptors,
            ))))
        }
        _ => None,
    }
}

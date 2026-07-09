use crate::host::{
    routes::descriptors::{
        route_descriptor_value, validate_route_descriptor_contract, SUPPORTED_ROUTES,
    },
    snapshot_value, string_arg, EditorHost, EditorHostErrorKind, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Headless.Snapshot" => Some(EditorHostResponse::success(Some(
            snapshot_value(&host.service.snapshot()),
        ))),
        "Acacia.Editor.Headless.DescribeRoute" => Some(describe_route_route(request)),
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

fn describe_route_route(request: &EditorHostRequest) -> EditorHostResponse {
    let route = match string_arg(request, "route") {
        Ok(route) => route,
        Err(response) => return response,
    };
    match route_descriptor_value(&route) {
        Some(descriptor) => EditorHostResponse::success(Some(descriptor)),
        None => EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor host has no route descriptor for '{route}'."),
        ),
    }
}

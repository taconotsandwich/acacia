use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Packages.EnginePackages.GetPackages" => {
            Some(host.get_engine_packages_route())
        }
        "Acacia.Editor.Packages.EnginePackages.SetEnabled" => {
            Some(host.set_engine_packages_route(request))
        }
        _ => None,
    }
}

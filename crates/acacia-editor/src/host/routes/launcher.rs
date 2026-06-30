use crate::host::{
    launcher_project_info_value, launcher_settings_value, EditorHost, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Launcher.Launcher.RecentProjects" => {
            Some(EditorHostResponse::success(Some(EditorHostValue::List(
                host.launcher
                    .recent_projects()
                    .into_iter()
                    .map(launcher_project_info_value)
                    .collect(),
            ))))
        }
        "Acacia.Editor.Launcher.Launcher.Settings" => {
            Some(EditorHostResponse::success(Some(launcher_settings_value())))
        }
        "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => {
            Some(host.validate_project_path_route(request))
        }
        "Acacia.Editor.Launcher.Launcher.OpenProject" => Some(host.open_project_route(request)),
        "Acacia.Editor.Launcher.Launcher.CreateProject" => Some(host.create_project_route(request)),
        "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => {
            Some(host.register_existing_project_route(request))
        }
        "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => {
            Some(host.remove_recent_project_route(request))
        }
        _ => None,
    }
}

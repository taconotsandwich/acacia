use crate::host::{command_response, EditorHost, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Build.BuildScripts" => {
            Some(command_response(host.build_scripts_route(), None))
        }
        "Acacia.Editor.Scripting.ScriptReloadState" => Some(host.scripting_reload_state_route()),
        "Acacia.Editor.Scripting.SetScriptChangePolicy" => {
            Some(host.set_script_change_policy_route(request))
        }
        "Acacia.Editor.Scripting.ReloadScripts" => Some(host.reload_scripts_route()),
        "Acacia.Editor.Scripting.LockScriptReload" => Some(host.lock_script_reload_route()),
        "Acacia.Editor.Scripting.UnlockScriptReload" => Some(host.unlock_script_reload_route()),
        "Acacia.Editor.Build.BuildPlayer" => Some(host.build_player_route(request)),
        "Acacia.Editor.Build.CreateScript" => Some(host.build_create_script_route(request)),
        _ => None,
    }
}

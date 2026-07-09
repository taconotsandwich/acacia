#[path = "build/scripts.rs"]
mod scripts;

use crate::host::{
    command_response, optional_string_arg, string_arg, EditorHost, EditorHostRequest,
    EditorHostResponse, EditorHostValue,
};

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

impl EditorHost {
    fn build_player_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let headless = matches!(
            request.arguments.get("headless"),
            Some(EditorHostValue::Bool(true))
        );
        let options = crate::project::PlayerBuildOptions {
            profile: optional_string_arg(request, "profile").unwrap_or_else(|| "dev".to_string()),
            target: optional_string_arg(request, "target"),
            headless,
        };
        let (result, output) = self.service.build_player(options);
        command_response(result, output.map(EditorHostValue::String))
    }

    fn build_create_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.service.create_script_asset(&name), None)
    }
}

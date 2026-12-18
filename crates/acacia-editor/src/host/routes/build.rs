use crate::session::EditorSession;
use acacia_asset::RuntimeRole;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{BuildRoute, job_start_value},
};

#[path = "build/scripts.rs"]
mod scripts;

use crate::host::{command_response, optional_string_arg, string_arg};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: BuildRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        BuildRoute::BuildBuildScripts => {
            let result = host.build_scripts_route();
            let value = job_start_value(None, result.message.clone());
            command_response(result, Some(value))
        }
        BuildRoute::ScriptingScriptReloadState => host.scripting_reload_state_route(),
        BuildRoute::ScriptingSetScriptChangePolicy => host.set_script_change_policy_route(request),
        BuildRoute::ScriptingReloadScripts => host.reload_scripts_route(),
        BuildRoute::ScriptingLockScriptReload => host.lock_script_reload_route(),
        BuildRoute::ScriptingUnlockScriptReload => host.unlock_script_reload_route(),
        BuildRoute::BuildBuildPlayer => host.build_player_route(request),
        BuildRoute::BuildCreateScript => host.build_create_script_route(request),
    }
}

impl EditorSession {
    fn build_player_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let role = match optional_string_arg(request, "role").as_deref() {
            None | Some("client") => RuntimeRole::Client,
            Some("server") => RuntimeRole::Server,
            Some(other) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Unknown role '{other}'; expected 'client' or 'server'."),
                );
            }
        };
        let options = crate::project::PlayerBuildOptions {
            profile: optional_string_arg(request, "profile").unwrap_or_else(|| "dev".to_string()),
            target: optional_string_arg(request, "target"),
            role,
            output_path: optional_string_arg(request, "outputPath").map(Into::into),
            startup_node_asset: optional_string_arg(request, "startupNodeAsset"),
            aot: match request.arguments.get("aot") {
                Some(EditorHostValue::Bool(value)) => Some(*value),
                _ => None,
            },
        };
        // A bare session builds before it answers, so the job is already over:
        // no id to follow, and the build's summary line as the message.
        let (result, output) = self.build_player(options);
        let value = job_start_value(None, output.unwrap_or_else(|| result.message.clone()));
        command_response(result, Some(value))
    }

    fn build_create_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.create_script_asset(&name), None)
    }
}

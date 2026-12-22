use crate::session::EditorSession;
use acacia_asset::RuntimeRole;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    build::PlayerBuildCall,
    routes::{BuildRoute, LiveArguments, api, job_start_value, route_spec, validate_live_arguments},
};

#[path = "build/scripts.rs"]
mod scripts;

use crate::host::{command_response, string_arg};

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
        let spec = route_spec(api::PROJECT_BUILD).expect("the player build route is registered");
        let direct = match validate_live_arguments(spec, &request.arguments) {
            Ok(LiveArguments::BuildPlayer(PlayerBuildCall::Direct(direct))) => direct,
            Ok(LiveArguments::BuildPlayer(PlayerBuildCall::Pipeline(_))) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    "Pipeline builds require a live editor session.",
                );
            }
            Ok(_) => unreachable!("the player build route binds to LiveRoute::BuildPlayer"),
            Err(error) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string());
            }
        };
        let role = match direct.role.as_deref() {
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
            profile: direct.profile.unwrap_or_else(|| "dev".to_string()),
            target: direct.target,
            role,
            output_path: direct.output_path.map(Into::into),
            startup_node_asset: direct.startup_node_asset,
            aot: direct.aot,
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

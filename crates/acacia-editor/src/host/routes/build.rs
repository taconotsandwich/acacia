use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::BuildRoute};

#[path = "build/scripts.rs"]
mod scripts;

use crate::host::{command_response, string_arg};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: BuildRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        BuildRoute::ScriptingScriptReloadState => host.scripting_reload_state_route(),
        BuildRoute::ScriptingSetScriptChangePolicy => host.set_script_change_policy_route(request),
        BuildRoute::ScriptingLockScriptReload => host.lock_script_reload_route(),
        BuildRoute::ScriptingUnlockScriptReload => host.unlock_script_reload_route(),
        BuildRoute::BuildCreateScript => host.build_create_script_route(request),
    }
}

impl EditorSession {
    fn build_create_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.create_script_asset(&name), None)
    }
}

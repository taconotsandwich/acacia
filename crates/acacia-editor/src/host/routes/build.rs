use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::BuildRoute};
use serde_json::json;

#[path = "build/scripts.rs"]
mod scripts;

use crate::host::{route_args::string_arg, values::command_response};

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
        let (result, path) = self.create_script_asset(&name);
        let value = path.map(|path| EditorHostValue::from_json(json!({"path":path})));
        command_response(result, value)
    }
}

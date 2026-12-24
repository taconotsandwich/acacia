use crate::session::EditorSession;
use crate::{
    host::values::{
        command_response, object, parse_script_change_policy, script_change_policy_label, script_reload_state_label,
    },
    session::EditorCommandResult,
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot report different reload states.
    pub(super) fn scripting_reload_state_route(&self) -> EditorHostResponse {
        crate::host::queries::session::script_reload_state(&self.snapshot())
    }

    pub(super) fn set_script_change_policy_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(policy) = request
            .arguments
            .get("policy")
            .and_then(EditorHostValue::as_str)
            .and_then(parse_script_change_policy)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SetScriptChangePolicy requires policy: ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            );
        };
        self.set_script_change_policy(policy);
        command_response(
            EditorCommandResult::succeeded(
                format!("Script change policy set to {}.", script_change_policy_label(policy)),
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([
                ("policy", script_change_policy_label(policy).into()),
                ("state", script_reload_state_label(self.script_reload_state()).into()),
            ])),
        )
    }

    pub(super) fn lock_script_reload_route(&mut self) -> EditorHostResponse {
        self.lock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                "Script reload locked.",
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([("locked", true.into())])),
        )
    }

    pub(super) fn unlock_script_reload_route(&mut self) -> EditorHostResponse {
        let unlocked = self.unlock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                if unlocked {
                    "Script reload unlocked."
                } else {
                    "Script reload was not locked."
                },
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([("locked", self.script_reload_locked().into())])),
        )
    }
}

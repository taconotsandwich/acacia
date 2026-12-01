use crate::{
    play::ScriptReloadResult,
    session::{ScriptChangePolicy, ScriptReloadState},
};
use acacia_editor_protocol::EditorHostValue;
use acacia_scripting_core::ScriptReloadMode;

use super::object;

pub(crate) fn script_reload_result_value(result: &ScriptReloadResult) -> EditorHostValue {
    object([
        (
            "mode",
            match result.mode {
                ScriptReloadMode::Patch => "Patch",
                ScriptReloadMode::Full => "Full",
            }
            .into(),
        ),
        ("message", result.message.clone().into()),
    ])
}

pub(crate) fn script_reload_state_label(state: ScriptReloadState) -> &'static str {
    match state {
        ScriptReloadState::Idle => "Idle",
        ScriptReloadState::Building => "Building",
        ScriptReloadState::ReloadPending => "ReloadPending",
        ScriptReloadState::Reloading => "Reloading",
        ScriptReloadState::ReloadFailed => "ReloadFailed",
    }
}

pub(crate) fn script_change_policy_label(policy: ScriptChangePolicy) -> &'static str {
    match policy {
        ScriptChangePolicy::ReloadAndContinue => "ReloadAndContinue",
        ScriptChangePolicy::ReloadAfterPlay => "ReloadAfterPlay",
        ScriptChangePolicy::StopPlayAndReload => "StopPlayAndReload",
    }
}

pub(crate) fn parse_script_change_policy(value: &str) -> Option<ScriptChangePolicy> {
    match value {
        "ReloadAndContinue" => Some(ScriptChangePolicy::ReloadAndContinue),
        "ReloadAfterPlay" => Some(ScriptChangePolicy::ReloadAfterPlay),
        "StopPlayAndReload" => Some(ScriptChangePolicy::StopPlayAndReload),
        _ => None,
    }
}

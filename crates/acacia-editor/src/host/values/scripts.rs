use crate::session::{ScriptChangePolicy, ScriptReloadState};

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

route_group! {
    pub enum BuildRoute;
    pub static ROUTES;
    EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE => ScriptingScriptReloadState {
        api: "Acacia.Editor.Session.Scripting.ScriptReloadState",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingScriptReloadState)),
        description: "Return the editor script reload lifecycle state, active play-mode script-change policy, and reload lock status.",
        arguments: [
        ],
        result: "object: { state, policy, locked }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_SCRIPTING_SET_SCRIPT_CHANGE_POLICY => ScriptingSetScriptChangePolicy {
        api: "Acacia.Editor.Session.Scripting.SetScriptChangePolicy",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingSetScriptChangePolicy)),
        description: "Set how Build Scripts completion behaves while play mode has managed scripts loaded.",
        arguments: [
            ("policy", "string", true, "ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload."),
        ],
        result: "object: { policy, state }",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: [],
    }
    EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD => ScriptingLockScriptReload {
        api: "Acacia.Editor.Session.Scripting.LockScriptReload",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingLockScriptReload)),
        description: "Lock script reload during an unsafe editor interaction. Build Scripts completion leaves reload pending while locked.",
        arguments: [
        ],
        result: "object: { locked }",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: [],
    }
    EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD => ScriptingUnlockScriptReload {
        api: "Acacia.Editor.Session.Scripting.UnlockScriptReload",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingUnlockScriptReload)),
        description: "Release one script reload lock acquired by LockScriptReload.",
        arguments: [
        ],
        result: "object: { locked }",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: [],
    }
    PROJECT_SCRIPTS_CREATE => BuildCreateScript {
        api: "Acacia.Project.Scripts.Create",
        kind: Command,
        scope: Project,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::BuildCreateScript)),
        description: "Create a new C# script asset (AcaciaScript subclass) from the project template.",
        arguments: [
            ("name", "string", true, "Script class name (a valid C# identifier; the `.cs` file is created under assets/scripts/csharp)."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["The created script must be compiled with BuildScripts before it can be attached."],
    }
}

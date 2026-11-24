route_group! {
    pub enum BuildRoute;
    pub static ROUTES;
    BUILD_BUILD_SCRIPTS => BuildBuildScripts {
        api: "Acacia.Editor.Build.BuildScripts",
        kind: Job,
        binding: crate::routes::RouteBinding::Override { host: crate::routes::HostRoute::Build(BuildRoute::BuildBuildScripts), live: crate::routes::LiveRoute::BuildScripts },
        description: "Start the project's C# script build on the active editor surface.",
        arguments: [
        ],
        result: "object { jobId: u64 | null, message: string }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["A running editor or headless session starts the build as a job and answers at once with its id; follow it through Session.Jobs.List, whose final message says how it ended. An agentic run waits for that job before it finishes. A bare session with no background services builds before it answers and returns jobId null. A failure to start carries dotnet diagnostics in the error message. Requires the dotnet toolchain."],
    }
    SCRIPTING_SCRIPT_RELOAD_STATE => ScriptingScriptReloadState {
        api: "Acacia.Editor.Scripting.ScriptReloadState",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingScriptReloadState)),
        description: "Return the editor script reload lifecycle state, active play-mode script-change policy, and reload lock status.",
        arguments: [
        ],
        result: "object: { state, policy, locked }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    SCRIPTING_SET_SCRIPT_CHANGE_POLICY => ScriptingSetScriptChangePolicy {
        api: "Acacia.Editor.Scripting.SetScriptChangePolicy",
        kind: CommandValue,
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
    SCRIPTING_RELOAD_SCRIPTS => ScriptingReloadScripts {
        api: "Acacia.Editor.Scripting.ReloadScripts",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Override { host: crate::routes::HostRoute::Build(BuildRoute::ScriptingReloadScripts), live: crate::routes::LiveRoute::ReloadScripts },
        description: "Reload managed scripts inside the active play session using the current built assembly.",
        arguments: [
        ],
        result: "object: { mode, message }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession, crate::routes::RouteRequirement::CompiledScripts],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
    }
    SCRIPTING_LOCK_SCRIPT_RELOAD => ScriptingLockScriptReload {
        api: "Acacia.Editor.Scripting.LockScriptReload",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingLockScriptReload)),
        description: "Lock script reload during an unsafe editor interaction. Build Scripts completion leaves reload pending while locked.",
        arguments: [
        ],
        result: "object: { locked }",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: [],
    }
    SCRIPTING_UNLOCK_SCRIPT_RELOAD => ScriptingUnlockScriptReload {
        api: "Acacia.Editor.Scripting.UnlockScriptReload",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::ScriptingUnlockScriptReload)),
        description: "Release one script reload lock acquired by LockScriptReload.",
        arguments: [
        ],
        result: "object: { locked }",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: [],
    }
    BUILD_BUILD_PLAYER => BuildBuildPlayer {
        api: "Acacia.Editor.Build.BuildPlayer",
        kind: Job,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Build(BuildRoute::BuildBuildPlayer)),
        description: "Build a runnable player (game) for the open project by running the `acacia build` pipeline (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle).",
        arguments: [
            ("profile", "string", false, "Build profile: 'dev' (default) or 'release'."),
            ("target", "string", false, "Target platform (e.g. linux, windows, web); defaults to the host platform."),
            ("headless", "bool", false, "Build a headless / server target (default false)."),
            ("outputPath", "string", false, "Player bundle destination, relative to the project."),
            ("startupNodeAsset", "string", false, "Project-relative startup node override."),
            ("aot", "bool", false, "Requested AOT state; must agree with a fixed target runtime."),
        ],
        result: "object { jobId: u64 | null, message: string }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["Long-running: invokes the cargo + dotnet toolchains as a subprocess. A running editor or headless session starts the build as a job and answers at once with its id; follow it through Session.Jobs.List, whose final message carries the build output. An agentic run waits for that job before it finishes. A bare session with no background services builds before it answers, returns jobId null, and its message is the build output summary. A failure to start carries the reason in the error message. Requires the cargo and dotnet toolchains."],
    }
    BUILD_CREATE_SCRIPT => BuildCreateScript {
        api: "Acacia.Editor.Build.CreateScript",
        kind: Command,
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

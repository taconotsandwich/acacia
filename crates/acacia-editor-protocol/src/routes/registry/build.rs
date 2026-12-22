route_group! {
    pub enum BuildRoute;
    pub static ROUTES;
    PROJECT_SCRIPTS_BUILD => BuildBuildScripts {
        api: "Acacia.Project.Scripts.Build",
        kind: Job,
        scope: Project,
        binding: crate::routes::RouteBinding::Override { host: crate::routes::HostRoute::Build(BuildRoute::BuildBuildScripts), live: crate::routes::LiveRoute::BuildScripts },
        description: "Start the project's C# script build on the active editor surface.",
        arguments: [
        ],
        result: "object { jobId: u64 | null, message: string }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["A running editor or headless session starts the build as a job and answers at once with its id; follow it through Session.Jobs.List, whose final message says how it ended. An agentic run waits for that job before it finishes. A bare session with no background services builds before it answers and returns jobId null. A failure to start carries dotnet diagnostics in the error message. Requires the dotnet toolchain."],
    }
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
    EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS => ScriptingReloadScripts {
        api: "Acacia.Editor.Session.Scripting.ReloadScripts",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Override { host: crate::routes::HostRoute::Build(BuildRoute::ScriptingReloadScripts), live: crate::routes::LiveRoute::ReloadScripts },
        description: "Reload managed scripts inside the active play session using the current built assembly.",
        arguments: [
        ],
        result: "object: { mode, message }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession, crate::routes::RouteRequirement::CompiledScripts],
        refresh: [crate::routes::RefreshTarget::Scripts],
        notes: ["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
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
    PROJECT_BUILD => BuildBuildPlayer {
        api: "Acacia.Project.Build",
        kind: Job,
        scope: Project,
        binding: crate::routes::RouteBinding::Override {
            host: crate::routes::HostRoute::Build(BuildRoute::BuildBuildPlayer),
            live: crate::routes::LiveRoute::BuildPlayer,
        },
        description: "Build a runnable player (game) for the open project by running the `acacia build` pipeline (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle).",
        arguments: [
            (
                "profile",
                "string | object",
                false,
                "Build profile: 'dev' (default) or 'release' for direct builds, \
                 or a BuildProfile object for pipeline builds."
            ),
            ("target", "string", false, "Target platform (e.g. linux, windows, web); defaults to the host platform."),
            ("role", "string", false, "Player role: 'client' (default) or 'server'."),
            ("outputPath", "string", false, "Player bundle destination, relative to the project."),
            ("startupNodeAsset", "string", false, "Project-relative startup node override."),
            ("aot", "bool", false, "Requested AOT state; must agree with a fixed target runtime."),
            (
                "id",
                "string",
                false,
                "Canonical target-dev or target-release profile id \
                 (with a -server suffix for the server) for pipeline builds."
            ),
            ("options", "object | null", false, "Build options for pipeline builds; omitted means defaults."),
            (
                "host",
                "string",
                false,
                "Host profile of the project's [build.host.<name>] tables. Command line only."
            ),
            (
                "managedMode",
                "string",
                false,
                "Managed scripting runtime: 'coreclr' or 'nativeaot'. Command line only."
            ),
            ("sizeReport", "bool", false, "Report the bundle's size by category and group. Command line only."),
            (
                "sizeReference",
                "integer",
                false,
                "Size in bytes the size report compares the bundle with; asks for the report too. \
                 Command line only."
            ),
            (
                "importCacheRetry",
                "string",
                false,
                "Whether an import that fails on a cache entry clears it and runs again: 'once' or 'off'. \
                 Command line only."
            ),
        ],
        result: "object { jobId: u64 | null, message: string } | BuildReport",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [
            crate::routes::RefreshTarget::Project,
            crate::routes::RefreshTarget::Jobs,
            crate::routes::RefreshTarget::Console,
            crate::routes::RefreshTarget::Scripts,
        ],
        notes: [
            "Pass either direct player build arguments (target, profile string, role, outputPath, \
             startupNodeAsset, aot) or a pipeline request (exactly one of id or profile object, \
             plus optional options).",
            "The `acacia build` command line takes only the direct arguments; it runs the build in its \
             own process and returns the BuildReport.",
            "Long-running: invokes the cargo + dotnet toolchains as a subprocess. Direct builds and pipeline requests with waitForCompletion=false start the build as a job and answer at once with its id; follow it through Session.Jobs.List, whose final message carries the build output. Pipeline requests with waitForCompletion=true (default) wait for completion and return a BuildReport. An agentic run waits for a started job before it finishes. A bare session with no background services builds direct requests before it answers, returns jobId null, and its message is the build output summary. A failure to start carries the reason in the error message. Requires the cargo and dotnet toolchains.",
        ],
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

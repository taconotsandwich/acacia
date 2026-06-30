use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Build.BuildScripts" => route_descriptor(
            route,
            "command",
            "Compile the project's C# scripts with `dotnet build`.",
            Vec::new(),
            "command result",
            vec!["On failure the command message carries the dotnet stdout/stderr so an agent can act on compile diagnostics. Requires the dotnet toolchain."],
        ),

        "Acacia.Editor.Scripting.ScriptReloadState" => route_descriptor(
            route,
            "query",
            "Return the editor script reload lifecycle state, active play-mode script-change policy, and reload lock status.",
            Vec::new(),
            "object: { state, policy, locked }",
            Vec::new(),
        ),

        "Acacia.Editor.Scripting.SetScriptChangePolicy" => route_descriptor(
            route,
            "command+value",
            "Set how Build Scripts completion behaves while play mode has managed scripts loaded.",
            vec![route_arg(
                "policy",
                "string",
                true,
                "ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            )],
            "object: { policy, state }",
            Vec::new(),
        ),

        "Acacia.Editor.Scripting.ReloadScripts" => route_descriptor(
            route,
            "command+value",
            "Reload managed scripts inside the active play session using the current built assembly.",
            Vec::new(),
            "object: { mode, message }",
            vec!["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
        ),

        "Acacia.Editor.Scripting.LockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Lock script reload during an unsafe editor interaction. Build Scripts completion leaves reload pending while locked.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),

        "Acacia.Editor.Scripting.UnlockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Release one script reload lock acquired by LockScriptReload.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),

        "Acacia.Editor.Build.BuildPlayer" => route_descriptor(
            route,
            "command",
            "Build a runnable player (game) for the open project by running the `acacia build` pipeline (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle). Returns the build output directory.",
            vec![
                route_arg(
                    "profile",
                    "string",
                    false,
                    "Build profile: 'dev' (default) or 'release'.",
                ),
                route_arg(
                    "target",
                    "string",
                    false,
                    "Target platform (e.g. linux, windows, web); defaults to the host platform.",
                ),
                route_arg(
                    "headless",
                    "bool",
                    false,
                    "Build a headless / server target (default false).",
                ),
            ],
            "command result; value is the build output summary (the output directory)",
            vec!["Long-running: invokes the cargo + dotnet toolchains as a subprocess. On failure the message carries the build output so an agent can diagnose. Requires the cargo and dotnet toolchains."],
        ),

        "Acacia.Editor.Build.CreateScript" => route_descriptor(
            route,
            "command",
            "Create a new C# script asset (AcaciaScript subclass) from the project template.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Script class name (a valid C# identifier; the `.cs` file is created under assets/scripts).",
            )],
            "command result",
            vec!["The created script must be compiled with BuildScripts before it can be attached."],
        ),
        _ => return None,
    };
    Some(descriptor)
}

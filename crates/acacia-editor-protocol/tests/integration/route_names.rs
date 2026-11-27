//! Every route is named `Acacia.Editor.<Area>.<Service>.<Operation>`, so an
//! agent that knows one route can guess where its neighbours live.

use acacia_editor_protocol::routes::route_ids;

const PREFIX: &str = "Acacia.Editor.";

/// The domains a route may sit under. A surface (`Headless`, `Live`) or a
/// session concept (`Session`) is not a domain. Keep sorted.
const AREAS: &[&str] = &[
    "Assets",
    "Authoring",
    "Build",
    "Diagnostics",
    "Inspection",
    "Launcher",
    "Packages",
    "Reflection",
    "Settings",
    "UI",
    "Undo",
    "Viewports",
    "Windows",
    "World",
];

/// Routes named before these rules. A ratchet like .config/source-caps.tsv: a
/// route renamed to fit loses its entry, or the test fails, and no new route
/// joins. Keep sorted.
const UNCONFORMING: &[&str] = &[
    "Acacia.Editor.Build.BuildPlayer",
    "Acacia.Editor.Build.BuildScripts",
    "Acacia.Editor.Build.CreateScript",
    "Acacia.Editor.Dock.SelectPanel",
    "Acacia.Editor.EditorApplication.EnterPlayMode",
    "Acacia.Editor.EditorApplication.ExitPlayMode",
    "Acacia.Editor.EditorApplication.PausePlayMode",
    "Acacia.Editor.EditorApplication.PlayModeState",
    "Acacia.Editor.EditorApplication.PlayStateSnapshot",
    "Acacia.Editor.EditorApplication.RenderFrame",
    "Acacia.Editor.EditorApplication.RepaintAll",
    "Acacia.Editor.EditorApplication.SaveAll",
    "Acacia.Editor.EditorApplication.SaveCurrentWorld",
    "Acacia.Editor.EditorApplication.SendCommand",
    "Acacia.Editor.EditorApplication.SendInput",
    "Acacia.Editor.EditorApplication.SendPointer",
    "Acacia.Editor.EditorApplication.Session",
    "Acacia.Editor.EditorApplication.StepFrame",
    "Acacia.Editor.EditorEvents.Subscribe",
    "Acacia.Editor.EditorEvents.Unsubscribe",
    "Acacia.Editor.GameView.InputState",
    "Acacia.Editor.GameView.Play",
    "Acacia.Editor.GameView.RenderFrame",
    "Acacia.Editor.GameView.SendInput",
    "Acacia.Editor.GameView.SendText",
    "Acacia.Editor.Headless.DescribeRoute",
    "Acacia.Editor.Headless.DescribeRoutes",
    "Acacia.Editor.Headless.Snapshot",
    "Acacia.Editor.Launcher.Launcher.CreateProject",
    "Acacia.Editor.Launcher.Launcher.OpenProject",
    "Acacia.Editor.Launcher.Launcher.RecentProjects",
    "Acacia.Editor.Launcher.Launcher.RegisterExistingProject",
    "Acacia.Editor.Launcher.Launcher.RemoveRecentProject",
    "Acacia.Editor.Launcher.Launcher.Settings",
    "Acacia.Editor.Launcher.Launcher.ValidateProjectPath",
    "Acacia.Editor.Live.SelectAsset",
    "Acacia.Editor.Live.TimelineScrub",
    "Acacia.Editor.Scripting.LockScriptReload",
    "Acacia.Editor.Scripting.ReloadScripts",
    "Acacia.Editor.Scripting.ScriptReloadState",
    "Acacia.Editor.Scripting.SetScriptChangePolicy",
    "Acacia.Editor.Scripting.UnlockScriptReload",
    "Acacia.Editor.Session.Jobs.EnqueueImportAsset",
    "Acacia.Editor.Session.Jobs.List",
    "Acacia.Editor.Session.Jobs.Run",
    "Acacia.Editor.Session.Jobs.RunNext",
    "Acacia.Editor.Viewport.RenderFrame",
    "Acacia.Editor.Viewports.Viewports.Close",
    "Acacia.Editor.Viewports.Viewports.Get",
    "Acacia.Editor.Viewports.Viewports.GetOpenViewports",
    "Acacia.Editor.Viewports.Viewports.Open",
    "Acacia.Editor.Viewports.Viewports.SetViewportRect",
];

#[test]
fn route_names_name_an_area_a_service_and_an_operation() {
    crate::initialize_editor_registry();
    let mut violations = Vec::new();
    for route in route_ids() {
        let listed = UNCONFORMING.contains(&route.api);
        match (naming_problem(route.api), listed) {
            (Some(problem), false) => violations.push(format!("{}: {problem}", route.api)),
            (None, true) => violations.push(format!(
                "{}: follows the rules now; remove it from UNCONFORMING",
                route.api
            )),
            _ => {}
        }
    }
    for api in UNCONFORMING {
        if !route_ids().any(|route| route.api == *api) {
            violations.push(format!(
                "{api}: names no route; remove it from UNCONFORMING"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "route names must be Acacia.Editor.<Area>.<Service>.<Operation>:\n{}",
        violations.join("\n")
    );
}

fn naming_problem(api: &str) -> Option<String> {
    let Some(rest) = api.strip_prefix(PREFIX) else {
        return Some(format!("does not start with {PREFIX}"));
    };
    let parts = rest.split('.').collect::<Vec<_>>();
    if let Some(part) = parts.iter().find(|part| !is_pascal_case(part)) {
        return Some(format!("`{part}` is not a PascalCase identifier"));
    }
    let [area, service, _operation] = parts[..] else {
        return Some(format!(
            "has {} parts after {PREFIX}, not <Area>.<Service>.<Operation>",
            parts.len()
        ));
    };
    if service == area {
        return Some(format!("service `{service}` repeats its area"));
    }
    if !AREAS.contains(&area) {
        return Some(format!(
            "`{area}` is not one of the areas: {}",
            AREAS.join(", ")
        ));
    }
    None
}

fn is_pascal_case(part: &str) -> bool {
    let mut chars = part.chars();
    chars.next().is_some_and(|first| first.is_ascii_uppercase())
        && chars.all(|rest| rest.is_ascii_alphanumeric())
}

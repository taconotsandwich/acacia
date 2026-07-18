use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
        "Acacia.Editor.Launcher.Launcher.RecentProjects" => route_descriptor(
            route,
            "query",
            "List recent projects known to the launcher service.",
            Vec::new(),
            "list<LauncherProjectInfo>",
            Vec::new(),
        ),

        "Acacia.Editor.Launcher.Launcher.Settings" => route_descriptor(
            route,
            "query",
            "Return launcher defaults such as project directory and theme.",
            Vec::new(),
            "object LauncherSettings",
            Vec::new(),
        ),

        "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => route_descriptor(
            route,
            "query",
            "Validate whether a filesystem path points at an Acacia project.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectStatus",
            Vec::new(),
        ),

        "Acacia.Editor.Launcher.Launcher.OpenProject" => route_descriptor(
            route,
            "command",
            "Open a project in this headless editor host.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            vec!["The CLI --project option runs this route before the requested editor action."],
        ),

        "Acacia.Editor.Launcher.Launcher.CreateProject" => route_descriptor(
            route,
            "command+value",
            "Create a project and open it in this headless editor host.",
            vec![
                route_arg(
                    "path",
                    "string",
                    false,
                    "Full project directory path. Alternative to options.",
                ),
                route_arg(
                    "options",
                    "object { name: string, location: string, templateId: string }",
                    false,
                    "Project name and parent directory. Alternative to path.",
                ),
            ],
            "object LauncherProjectResult",
            vec!["Either path or options is required."],
        ),

        "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => route_descriptor(
            route,
            "command+value",
            "Add an existing project to the launcher recents list.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            Vec::new(),
        ),

        "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => route_descriptor(
            route,
            "command",
            "Remove a project path from launcher recents.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "command result",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

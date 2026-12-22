route_group! {
    pub enum LauncherRoute in Launcher;
    pub static ROUTES;
    LAUNCHER_PROJECTS_LIST => LauncherLauncherRecentProjects {
        api: "Acacia.Launcher.Projects.List",
        kind: Query,
        scope: Launcher,
        description: "List recent projects known to the launcher service.",
        arguments: [
        ],
        result: "list<LauncherProjectInfo>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_SETTINGS_GET => LauncherLauncherSettings {
        api: "Acacia.Launcher.Settings.Get",
        kind: Query,
        scope: Launcher,
        description: "Return launcher defaults such as project directory and theme.",
        arguments: [
        ],
        result: "object LauncherSettings",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_PROJECTS_CHECK => LauncherLauncherValidateProjectPath {
        api: "Acacia.Launcher.Projects.Check",
        kind: Query,
        scope: Launcher,
        description: "Validate whether a filesystem path points at an Acacia project.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectStatus",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_EDITOR_START => LauncherLauncherOpenProject {
        api: "Acacia.Launcher.Editor.Start",
        kind: CommandValue,
        scope: Launcher,
        description: "Open a project in this headless editor host.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectInfo | null",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Project, crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Assets],
        notes: ["The CLI --project option runs this route before the requested editor action."],
    }
    LAUNCHER_PROJECTS_CREATE => LauncherLauncherCreateProject {
        api: "Acacia.Launcher.Projects.Create",
        kind: CommandValue,
        scope: Launcher,
        description: "Create a project and open it in this headless editor host.",
        arguments: [
            ("path", "string", false, "Full project directory path. Alternative to options."),
            ("options", "object { name: string, location: string, templateId: string }", false, "Project name and parent directory. Alternative to path."),
        ],
        result: "object LauncherProjectResult",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Project, crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Assets],
        notes: ["Either path or options is required."],
    }
    LAUNCHER_PROJECTS_REGISTER => LauncherLauncherRegisterExistingProject {
        api: "Acacia.Launcher.Projects.Register",
        kind: CommandValue,
        scope: Launcher,
        description: "Add an existing project to the launcher recents list.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectInfo | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_PROJECTS_REMOVE => LauncherLauncherRemoveRecentProject {
        api: "Acacia.Launcher.Projects.Remove",
        kind: Command,
        scope: Launcher,
        description: "Remove a project path from launcher recents.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

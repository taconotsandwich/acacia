route_group! {
    pub enum LauncherRoute;
    pub static ROUTES;
    LAUNCHER_LAUNCHER_RECENT_PROJECTS => LauncherLauncherRecentProjects {
        api: "Acacia.Editor.Launcher.Launcher.RecentProjects",
        kind: Query,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRecentProjects)),
        description: "List recent projects known to the launcher service.",
        arguments: [
        ],
        result: "list<LauncherProjectInfo>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_LAUNCHER_SETTINGS => LauncherLauncherSettings {
        api: "Acacia.Editor.Launcher.Launcher.Settings",
        kind: Query,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherSettings)),
        description: "Return launcher defaults such as project directory and theme.",
        arguments: [
        ],
        result: "object LauncherSettings",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_LAUNCHER_VALIDATE_PROJECT_PATH => LauncherLauncherValidateProjectPath {
        api: "Acacia.Editor.Launcher.Launcher.ValidateProjectPath",
        kind: Query,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherValidateProjectPath)),
        description: "Validate whether a filesystem path points at an Acacia project.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectStatus",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_LAUNCHER_OPEN_PROJECT => LauncherLauncherOpenProject {
        api: "Acacia.Editor.Launcher.Launcher.OpenProject",
        kind: CommandValue,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherOpenProject)),
        description: "Open a project in this headless editor host.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectInfo | null",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Project, crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Assets],
        notes: ["The CLI --project option runs this route before the requested editor action."],
    }
    LAUNCHER_LAUNCHER_CREATE_PROJECT => LauncherLauncherCreateProject {
        api: "Acacia.Editor.Launcher.Launcher.CreateProject",
        kind: CommandValue,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherCreateProject)),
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
    LAUNCHER_LAUNCHER_REGISTER_EXISTING_PROJECT => LauncherLauncherRegisterExistingProject {
        api: "Acacia.Editor.Launcher.Launcher.RegisterExistingProject",
        kind: CommandValue,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRegisterExistingProject)),
        description: "Add an existing project to the launcher recents list.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectInfo | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_LAUNCHER_REMOVE_RECENT_PROJECT => LauncherLauncherRemoveRecentProject {
        api: "Acacia.Editor.Launcher.Launcher.RemoveRecentProject",
        kind: Command,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRemoveRecentProject)),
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

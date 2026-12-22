route_group! {
    pub enum LauncherRoute;
    pub static ROUTES;
    LAUNCHER_PROJECTS_LIST => LauncherLauncherRecentProjects {
        api: "Acacia.Launcher.Projects.List",
        kind: Query,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRecentProjects)),
        description: "List the projects the launcher shows, the one opened last first.",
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
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherSettings)),
        description: "Return the launcher's settings: the folder for new projects and the graphics backend.",
        arguments: [
        ],
        result: "object LauncherSettings",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_SETTINGS_SET => LauncherLauncherSetSettings {
        api: "Acacia.Launcher.Settings.Set",
        kind: Command,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherSetSettings),
        ),
        description: "Change the launcher settings it is given, and leave the others as they are.",
        arguments: [
            ("projectRoot", "string", false, "Folder for new projects, made when it is missing."),
            ("graphicsBackend", "string: native | wgpu", false, "Backend every editor starts on."),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: ["At least one setting is required."],
    }
    LAUNCHER_PROJECTS_CHECK => LauncherLauncherValidateProjectPath {
        api: "Acacia.Launcher.Projects.Check",
        kind: Query,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherValidateProjectPath)),
        description: "Check the project in a folder, and say what keeps an editor from opening it.",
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
    LAUNCHER_PROJECTS_CREATE => LauncherLauncherCreateProject {
        api: "Acacia.Launcher.Projects.Create",
        kind: CommandValue,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherCreateProject)),
        description: "Create a project and put it on the launcher's list. Acacia.Launcher.Editor.Start opens it.",
        arguments: [
            ("path", "string", false, "Folder of the new project, which names it. Alternative to a name in options."),
            (
                "options",
                "object { name?: string, location?: string, templateId?: string, packages?: list<string>, \
                 skipGitInit?: bool }",
                false,
                "Name and parent folder of the project, and what it starts from."
            ),
        ],
        result: "object LauncherProjectInfo",
        requirements: [],
        refresh: [],
        notes: [
            "Either path or a name in options is required.",
            "Without a location, the project goes into the launcher's folder for new projects.",
            "Without a template or a list of engine packages, the project starts from the default template.",
        ],
    }
    LAUNCHER_PROJECTS_REGISTER => LauncherLauncherRegisterExistingProject {
        api: "Acacia.Launcher.Projects.Register",
        kind: CommandValue,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRegisterExistingProject)),
        description: "Put an existing project on the launcher's list.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectInfo",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_PROJECTS_REMOVE => LauncherLauncherRemoveRecentProject {
        api: "Acacia.Launcher.Projects.Remove",
        kind: Command,
        scope: Launcher,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Launcher(LauncherRoute::LauncherLauncherRemoveRecentProject)),
        description: "Take a project off the launcher's list. Its folder stays.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

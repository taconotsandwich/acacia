route_group! {
    pub enum LauncherRoute in Launcher;
    pub static ROUTES;
    LAUNCHER_PROJECTS_LIST => LauncherLauncherRecentProjects {
        api: "Acacia.Launcher.Projects.List",
        kind: Query,
        scope: Launcher,
        agent: true,
        description: "List the projects the launcher shows, the one opened last first.",
        arguments: [
            (
                "recentOnly",
                "bool",
                false,
                "List only the recent projects, which ClearRecent forgets; defaults to false."
            ),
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
        agent: true,
        description: "Return the launcher's settings: the folders for new projects and new packages, and the \
                      graphics backend.",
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
        agent: true,
        description: "Change the launcher settings it is given, and leave the others as they are.",
        arguments: [
            ("projectRoot", "string", false, "Folder for new projects, made when it is missing."),
            ("packageRoot", "string", false, "Folder for new packages, made when it is missing."),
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
        agent: true,
        description: "Check the project in a folder, and say what keeps an editor from opening it.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "object LauncherProjectStatus",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_EDITOR_START => LauncherLauncherStartEditor {
        api: "Acacia.Launcher.Editor.Start",
        kind: Job,
        scope: Launcher,
        agent: true,
        description: "Start an editor on a project, windowed or headless, in a process of its own.",
        arguments: [
            ("project", "string", true, "Project directory path."),
            ("headless", "bool", false, "Start without a window; defaults to false."),
            (
                "idleTimeoutSeconds",
                "u64",
                false,
                "How long a headless editor stays with no client and no work; without it the editor stays until it is \
                 closed."
            ),
        ],
        result: "object { project: string, pid: u64, mode: string (live | headless), session: string | null, \
                 socket: string | null }",
        requirements: [],
        refresh: [],
        notes: [
            "The editor is ready when the run ends, and the result says where it answers: its session and control \
             socket, null for a windowed editor whose control endpoint did not open.",
            "Cancelling the run stops the editor.",
            "A project that an editor has open is refused with a State error that names the editor.",
            "Code in a running editor's process gets the run job to observe at once, as jobId. A bare session with no \
             background services answers when the editor is ready.",
        ],
    }
    LAUNCHER_PROJECTS_CREATE => LauncherLauncherCreateProject {
        api: "Acacia.Launcher.Projects.Create",
        kind: CommandValue,
        scope: Launcher,
        agent: true,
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
    LAUNCHER_PACKAGES_CREATE => LauncherPackagesCreate {
        api: "Acacia.Launcher.Packages.Create",
        kind: CommandValue,
        scope: Launcher,
        agent: true,
        description: "Create a package: its manifest, asset and world folders, C# project and git repository.",
        arguments: [
            ("path", "string", false, "Folder of the new package, which names it. Alternative to a name in options."),
            ("options", "object { name?: string, location?: string }", false, "Name and parent folder of the package."),
        ],
        result: "object { name: string, path: string }",
        requirements: [],
        refresh: [],
        notes: [
            "Either path or a name in options is required.",
            "Without a location, the package goes into the launcher's folder for new packages.",
            "The name is one folder name of ASCII letters, digits, '-', '_' and '.'.",
            "A name that starts with '.' or is a Windows device name such as NUL is refused.",
            "A folder that already exists is refused and left as it is.",
        ],
    }
    LAUNCHER_PROJECTS_REGISTER => LauncherLauncherRegisterExistingProject {
        api: "Acacia.Launcher.Projects.Register",
        kind: CommandValue,
        scope: Launcher,
        agent: true,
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
        agent: true,
        description: "Take a project off the launcher's list. Its folder stays.",
        arguments: [
            ("path", "string", true, "Project directory path."),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_PROJECTS_RENAME => LauncherLauncherRenameProject {
        api: "Acacia.Launcher.Projects.Rename",
        kind: CommandValue,
        scope: Launcher,
        agent: true,
        description: "Rename a closed project by renaming its <name>.acaprj manifest without renaming its folder.",
        arguments: [
            ("path", "string", true, "Project directory or .acaprj manifest path."),
            ("name", "string", true, "New project name (lowercase ASCII kebab-case)."),
        ],
        result: "object { oldName: string, newName: string, manifestPath: string, \
                 saveName: string, saveNameWritten: bool }",
        requirements: [],
        refresh: [],
        notes: [
            "Refuses if an editor currently has the project open.",
            "Writes [project].save_name with the old name if absent so saves stay linked.",
        ],
    }
    LAUNCHER_PROJECTS_CLEAR_RECENT => LauncherLauncherClearRecentProjects {
        api: "Acacia.Launcher.Projects.ClearRecent",
        kind: Command,
        scope: Launcher,
        agent: true,
        description: "Forget which projects were opened last. The list keeps every project.",
        arguments: [
            (
                "missingOnly",
                "bool",
                false,
                "Forget only the recent projects that would not open any more; defaults to false."
            ),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    LAUNCHER_FOCUS => LauncherFocus {
        api: "Acacia.Launcher.Focus",
        kind: Command,
        scope: Launcher,
        agent: false,
        description: "Bring the open launcher's window forward, rescan its projects, and open any requested project \
                      manifests.",
        arguments: [
            (
                "openFiles",
                "list<string>",
                false,
                "Optional .acaprj manifest paths to register and open in the running launcher."
            ),
        ],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: ["Only the open launcher app serves it, on launcher.sock."],
    }
}

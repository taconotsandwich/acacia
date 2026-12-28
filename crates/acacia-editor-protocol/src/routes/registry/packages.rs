route_group! {
    pub enum PackagesRoute in Packages;
    pub static ROUTES;
    PROJECT_ENGINE_PACKAGES_LIST => PackagesEnginePackagesGetPackages {
        api: "Acacia.Project.EnginePackages.List",
        kind: CommandValue,
        scope: Project,
        agent: true,
        description: "Recover interrupted package refreshes, then return the engine package catalog and the open project's requested/resolved package state.",
        arguments: [
        ],
        result: "object { requested: list<string>, enabled: list<string>, packages: list<EnginePackage> }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["`engine` is required and appears only in the resolved enabled list, never in requested."],
    }
    PROJECT_ENGINE_PACKAGES_SET_ENABLED => PackagesEnginePackagesSetEnabled {
        api: "Acacia.Project.EnginePackages.SetEnabled",
        kind: CommandValue,
        scope: Project,
        agent: true,
        description: "Replace the open project's requested optional engine packages.",
        arguments: [
            ("enabled", "list<string>", true, "Requested optional package IDs. Do not include the required `engine` package."),
        ],
        result: "object { requested: list<string>, enabled: list<string> }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Packages, crate::routes::RefreshTarget::Project],
        notes: [
            "Validates IDs and dependency closure through the shared engine package catalog before writing the \
             project manifest."
        ],
    }
    PROJECT_RENAME => ProjectRename {
        api: "Acacia.Project.Rename",
        kind: CommandValue,
        scope: Project,
        agent: true,
        description: "Rename the project by renaming its <name>.acaprj manifest without renaming the folder.",
        arguments: [
            ("name", "string", true, "New project name (lowercase ASCII kebab-case)."),
        ],
        result: "object { oldName: string, newName: string, manifestPath: string, \
                 saveName: string, saveNameWritten: bool }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Project],
        notes: [
            "Writes [project].save_name with the old name if absent so desktop, Play, and browser saves stay linked."
        ],
    }
}

route_group! {
    pub enum PackagesRoute;
    pub static ROUTES;
    PACKAGES_ENGINE_PACKAGES_GET_PACKAGES => PackagesEnginePackagesGetPackages {
        api: "Acacia.Editor.Packages.EnginePackages.GetPackages",
        kind: CommandValue,
        scope: Project,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Packages(PackagesRoute::PackagesEnginePackagesGetPackages)),
        description: "Recover interrupted package refreshes, then return the engine package catalog and the open project's requested/resolved package state.",
        arguments: [
        ],
        result: "object { requested: list<string>, enabled: list<string>, packages: list<EnginePackage> }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["`engine` is required and appears only in the resolved enabled list, never in requested."],
    }
    PACKAGES_ENGINE_PACKAGES_SET_ENABLED => PackagesEnginePackagesSetEnabled {
        api: "Acacia.Editor.Packages.EnginePackages.SetEnabled",
        kind: CommandValue,
        scope: Project,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Packages(PackagesRoute::PackagesEnginePackagesSetEnabled)),
        description: "Replace the open project's requested optional engine packages.",
        arguments: [
            ("enabled", "list<string>", true, "Requested optional package IDs. Do not include the required `engine` package."),
        ],
        result: "object { requested: list<string>, enabled: list<string> }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Packages, crate::routes::RefreshTarget::Project],
        notes: ["Validates IDs and dependency closure through the shared engine package catalog before writing acacia.toml."],
    }
}

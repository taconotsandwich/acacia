acacia_editor_protocol::route_group! {
    pub enum NavigationRoute;
    pub static ROUTES;
    EDITOR_SESSION_NAVIGATION_BAKE => Bake {
        api: "Acacia.Editor.Session.Navigation.Bake",
        kind: Job,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-navigation-core", operation: "Bake" })),
        description: "Bake a navmesh from triangle geometry and return the resulting mesh's polygon/vertex counts and bounds. A CPU bake that needs no active play session; requires a runtime backend with navigation support.",
        arguments: [
            ("vertices", "list<f64>", true, "Flat vertex positions as x, y, z triples (length divisible by 3)."),
            ("indices", "list<u64>", true, "Triangle indices into vertices (3 per triangle)."),
            ("cellSize", "f64", false, "Horizontal voxel size (default 0.3)."),
            ("cellHeight", "f64", false, "Vertical voxel size (default 0.2)."),
            ("agentRadius", "f64", false, "Agent radius (default 0.5)."),
            ("agentHeight", "f64", false, "Agent height (default 2.0)."),
            ("agentStepHeight", "f64", false, "Max step height (default 0.4)."),
            ("agentMaxSlopeDegrees", "f64", false, "Max walkable slope in degrees (default 45)."),
            ("twoSided", "bool", false, "Treat both face windings as walkable (default false; set when input winding is inconsistent)."),
        ],
        result: "object { jobId: u64 | null, message: string, result?: { polygonCount, vertexCount, boundsMin, boundsMax } }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::RuntimeBackend, acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-navigation2d", "acacia-navigation3d"])],
        refresh: [],
        notes: ["A running editor or headless session bakes in a play child of its own, one bake at a time, and answers at once with the job's id; follow it through Session.Jobs.List, where the finished job's result is the report. An agentic run waits for that job before it finishes and reports that result. A bare session with no background services bakes before it answers, with jobId null and the report as the result. Fails on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
    }
}

// Between the application and authoring groups, where the route stood
// before it moved here, so the registry keeps its order.
const PACKAGE_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 15,
        routes: ROUTES,
    };

#[cfg(test)]
#[path = "tests/routes.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PACKAGE_ROUTES);
}

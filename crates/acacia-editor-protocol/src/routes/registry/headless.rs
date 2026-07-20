route_group! {
    pub enum HeadlessRoute;
    pub static ROUTES;
    HEADLESS_SNAPSHOT => HeadlessSnapshot {
        api: "Acacia.Editor.Headless.Snapshot",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Headless(HeadlessRoute::HeadlessSnapshot)),
        description: "Return one compact editor state snapshot for agent synchronization.",
        arguments: [
        ],
        result: "object HeadlessSnapshot",
        requirements: [],
        refresh: [],
        notes: ["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
    }
    HEADLESS_DESCRIBE_ROUTE => HeadlessDescribeRoute {
        api: "Acacia.Editor.Headless.DescribeRoute",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Headless(HeadlessRoute::HeadlessDescribeRoute)),
        description: "Describe one canonical editor route across host and live surfaces.",
        arguments: [
            ("api", "string", true, "Canonical editor API to describe."),
        ],
        result: "object RouteSpecDescriptor",
        requirements: [],
        refresh: [],
        notes: [],
    }
    HEADLESS_DESCRIBE_ROUTES => HeadlessDescribeRoutes {
        api: "Acacia.Editor.Headless.DescribeRoutes",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Headless(HeadlessRoute::HeadlessDescribeRoutes)),
        description: "Return descriptors for the complete canonical editor route registry.",
        arguments: [
        ],
        result: "list<RouteSpecDescriptor>",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

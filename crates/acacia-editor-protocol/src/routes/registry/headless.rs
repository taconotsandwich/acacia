route_group! {
    pub enum HeadlessRoute;
    pub static ROUTES;
    EDITOR_SESSION_SNAPSHOT => HeadlessSnapshot {
        api: "Acacia.Editor.Session.Snapshot",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Headless(HeadlessRoute::HeadlessSnapshot)),
        description: "Return one compact editor state snapshot for agent synchronization.",
        arguments: [
        ],
        result: "object HeadlessSnapshot",
        requirements: [],
        refresh: [],
        notes: ["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
    }
}

route_group! {
    pub enum HeadlessRoute in Headless;
    pub static ROUTES;
    EDITOR_SESSION_SNAPSHOT => HeadlessSnapshot {
        api: "Acacia.Editor.Session.Snapshot",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Return one compact editor state snapshot for agent synchronization.",
        arguments: [
        ],
        result: "object HeadlessSnapshot",
        requirements: [],
        refresh: [],
        notes: ["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
    }
}

route_group! {
    pub enum JobsRoute in Jobs;
    pub static ROUTES;
    EDITOR_SESSION_JOBS_RUN_NEXT => SessionJobsRunNext {
        api: "Acacia.Editor.Session.Jobs.RunNext",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Run the next queued editor session job.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: [],
    }
    EDITOR_SESSION_JOBS_RUN => SessionJobsRun {
        api: "Acacia.Editor.Session.Jobs.Run",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Run a specific editor session job.",
        arguments: [
            ("id", "u64", true, "Editor job id."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: [],
    }
    EDITOR_SESSION_JOBS_LIST => SessionJobsList {
        api: "Acacia.Editor.Session.Jobs.List",
        kind: Query,
        scope: Session,
        agent: true,
        description: "List queued/completed editor session jobs.",
        arguments: [
        ],
        result: "list<EditorJobSnapshot>",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

route_group! {
    pub enum JobsRoute;
    pub static ROUTES;
    SESSION_JOBS_ENQUEUE_IMPORT_ASSET => SessionJobsEnqueueImportAsset {
        api: "Acacia.Editor.Session.Jobs.EnqueueImportAsset",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Jobs(JobsRoute::SessionJobsEnqueueImportAsset)),
        description: "Create an import-asset job without running it.",
        arguments: [
            ("path", "string", true, "Project-relative asset path."),
            ("label", "string", false, "Optional job label."),
        ],
        result: "u64 EditorJobId",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: ["Call Run with the returned id, or RunNext to run the oldest queued job."],
    }
    SESSION_JOBS_RUN_NEXT => SessionJobsRunNext {
        api: "Acacia.Editor.Session.Jobs.RunNext",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Jobs(JobsRoute::SessionJobsRunNext)),
        description: "Run the next queued editor session job.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: [],
    }
    SESSION_JOBS_RUN => SessionJobsRun {
        api: "Acacia.Editor.Session.Jobs.Run",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Jobs(JobsRoute::SessionJobsRun)),
        description: "Run a specific editor session job.",
        arguments: [
            ("id", "u64", true, "Editor job id."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: [],
    }
    SESSION_JOBS_LIST => SessionJobsList {
        api: "Acacia.Editor.Session.Jobs.List",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Jobs(JobsRoute::SessionJobsList)),
        description: "List queued/completed editor session jobs.",
        arguments: [
        ],
        result: "list<EditorJobSnapshot>",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

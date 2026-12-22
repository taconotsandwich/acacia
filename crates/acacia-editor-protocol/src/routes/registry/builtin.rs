// The routes every editor answers from what its session shows other threads,
// whatever the project loads.
route_group! {
    pub enum BuiltinRoute in Builtin;
    pub static ROUTES;
    EDITOR_SESSION_JOBS_CANCEL => JobsCancel {
        api: "Acacia.Editor.Session.Jobs.Cancel",
        kind: CommandValue,
        scope: Session,
        agent: true,
        off_thread: true,
        description: "Request cooperative cancellation of an invocation, answering with that invocation's state. \
                      Completed edits are retained; observe the job until terminal.",
        arguments: [
            ("jobId", "string", true, "Session-qualified job identifier."),
        ],
        result: "object Job",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Jobs],
        notes: [],
    }
    PROJECT_JOBS_READ_ARTIFACT => JobsReadArtifact {
        api: "Acacia.Project.Jobs.ReadArtifact",
        kind: Query,
        scope: Project,
        agent: true,
        off_thread: true,
        description: "Read one page of a result too large to return whole. A truncated result names its artifact; \
                      follow nextOffset until it is null. Works after the session that ran the job has ended.",
        arguments: [
            ("artifact", "string", true, "Artifact identifier from the truncated result."),
            ("offset", "u64", false, "Byte to read from: 0, or nextOffset of the previous page."),
            ("maxBytes", "u64", false, "Maximum bytes of text returned, up to 1048576."),
        ],
        result: "object { text: string, offset: u64, nextOffset: u64 | null, totalBytes: u64 }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_STATUS => Status {
        api: "Acacia.Editor.Session.Status",
        kind: Query,
        scope: Session,
        agent: true,
        off_thread: true,
        description: "Which session this is and whether it can take work now: ready is true with a project \
                      open, scripts settled and no build or import running. Reports the play and script \
                      states and the revisions expectRevision compares. Answers even while the session is busy.",
        arguments: [],
        result: "object { session: string, mode: string, pid: u64, project: string | null, ready: bool, \
                 projectOpen: bool, play: string, scripts: string, activeJobs: u64, dirty: bool, \
                 worldRevision: u64, assetsRevision: u64 }",
        requirements: [],
        refresh: [],
        notes: ["mode is headless or live."],
    }
    EDITOR_SESSION_CLOSE => Close {
        api: "Acacia.Editor.Session.Close",
        kind: CommandValue,
        scope: Session,
        agent: true,
        off_thread: true,
        description: "Close the editor that serves the session. A headless editor cancels its running jobs and \
                      ends without saving. An editor with a window closes as its Exit command does, so it asks about \
                      unsaved changes first.",
        arguments: [],
        result: "object { closing: bool }",
        requirements: [],
        refresh: [],
        notes: ["Answers before the editor has closed."],
    }
}

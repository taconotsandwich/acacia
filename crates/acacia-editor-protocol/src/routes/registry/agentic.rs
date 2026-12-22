route_group! {
    pub enum AgenticRoute;
    pub static ROUTES;
    AGENTIC_LIST => List {
        api: "list",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Agentic(AgenticRoute::List),
        description: "List loaded editor operations and optional schemas.",
        arguments: [
            ("query", "string", false, "Search operation names and descriptions."),
            ("operation", "string", false, "Exact operation name to describe."),
            ("schema", "bool", false, "Include JSON input and output schemas."),
            ("offset", "u64", false, "Pagination offset."),
            ("limit", "u64", false, "Maximum operations returned."),
        ],
        result: "object { tools: list<object>, total: u64, nextOffset: u64 | null, registryFingerprint: string }",
        requirements: [],
        refresh: [],
        notes: [concat!(
            "registryFingerprint changes when any route is added, removed, renamed, ",
            "or changes its contract."
        )],
    }
    AGENTIC_RUN => Run {
        api: "run",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Agentic(AgenticRoute::Run),
        description: "Submit one editor operation or an ordered batch for execution.",
        arguments: [
            ("operation", "string", false, "Loaded operation name."),
            ("args", "object", false, "Typed operation arguments."),
            ("batch", "list<object>", false, "Ordered sequence of calls."),
            ("maxBytes", "u64", false, "Maximum text response budget in bytes."),
            ("atomic", "bool", false, "Run the batch in one tick as a single undo step."),
            ("expectRevision", "u64", false, "Expected world revision."),
            ("readOnly", "bool", false, "Refuse mutating operations."),
        ],
        result: "object Job",
        requirements: [],
        refresh: [],
        notes: [],
    }
    AGENTIC_OBSERVE => Observe {
        api: "observe",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Agentic(AgenticRoute::Observe),
        description: "Observe an agentic job and stream editor events from a cursor.",
        arguments: [
            ("jobId", "string", false, "Session-qualified job identifier."),
            ("topic", "string", false, "Event topic filter, or * for all events."),
            ("cursor", "string", false, "Cursor from the previous page."),
            ("limit", "u64", false, "Maximum events returned."),
            ("waitMs", "u64", false, "Wait up to this many milliseconds for events."),
        ],
        result: "object { job: object | null, events: list<object>, cursor: string, gap: bool }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    AGENTIC_SESSION => Session {
        api: "agentic.session",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Agentic(AgenticRoute::Session),
        description: "Return the editor host session registration identity.",
        arguments: [],
        result: "object SessionRegistration",
        requirements: [],
        refresh: [],
        notes: [],
    }
    AGENTIC_STOP => Stop {
        api: "agentic.stop",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Agentic(AgenticRoute::Stop),
        description: "Cancel running agentic jobs and stop a headless editor host.",
        arguments: [],
        result: "object { stopping: bool }",
        requirements: [],
        refresh: [],
        notes: [],
    }
}

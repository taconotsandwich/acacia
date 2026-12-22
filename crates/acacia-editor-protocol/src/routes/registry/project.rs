pub mod api {
    pub const PROJECT_CHECK: &str = "Acacia.Project.Check";
    pub const PROJECT_DOCTOR: &str = "Acacia.Project.Doctor";
    pub const PROJECT_RUN: &str = "Acacia.Project.Run";
}

use acacia_scripting_tools::RouteScope;

use crate::routes::{Route, RouteArgument, RouteKind, RouteSpec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectRoute {
    Check,
    Doctor,
    Run,
}

/// The Project routes only the `acacia` command line serves.
pub static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        constant: "PROJECT_CHECK",
        api: api::PROJECT_CHECK,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        requirements: &[],
        description: concat!(
            "Check a project's manifest, engine packages and node files without changing them. ",
            "Name a path, a source or a DLC catalog to check that instead."
        ),
        arguments: &[
            RouteArgument {
                name: "path",
                ty: "string",
                required: false,
                description: "Node file or folder to check, absolute or relative to the working directory.",
            },
            RouteArgument {
                name: "source",
                ty: "string",
                required: false,
                description: "Text of a node file to check without reading one.",
            },
            RouteArgument {
                name: "pathLabel",
                ty: "string",
                required: false,
                description: "Name the errors of a checked file or source go by.",
            },
            RouteArgument {
                name: "dlc",
                ty: "string",
                required: false,
                description: "DLC catalog to check against the base catalog.",
            },
            RouteArgument {
                name: "against",
                ty: "string",
                required: false,
                description: "Base catalog of the DLC catalog.",
            },
        ],
        result: "object { checked: u64, errors: list<string>, duration_ms: f64 }",
        refresh: &[],
        notes: &["The job fails when the report holds an error."],
        route: Route::Project(ProjectRoute::Check),
    },
    RouteSpec {
        constant: "PROJECT_DOCTOR",
        api: api::PROJECT_DOCTOR,
        kind: RouteKind::Query,
        scope: RouteScope::Project,
        agent: true,
        requirements: &[],
        description: "Report whether the tools a project is built with are on this machine.",
        arguments: &[],
        result: concat!(
            "object { ready: bool, duration_ms: f64, host: object { os: string, architecture: string }, ",
            "checks: list<object { name: string, required: bool, available: bool, detail: string, ",
            "duration_ms: f64 }> }"
        ),
        refresh: &[],
        notes: &["The job fails when a required tool is missing."],
        route: Route::Project(ProjectRoute::Doctor),
    },
    RouteSpec {
        constant: "PROJECT_RUN",
        api: api::PROJECT_RUN,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        requirements: &[],
        description: "Build a project's player or server and run it until it ends.",
        arguments: &[
            RouteArgument {
                name: "profile",
                ty: "string",
                required: false,
                description: "Build profile: 'dev' (default) or 'release'.",
            },
            RouteArgument {
                name: "target",
                ty: "string",
                required: false,
                description: "Target platform (e.g. linux, android, web); defaults to the host platform.",
            },
            RouteArgument {
                name: "role",
                ty: "string",
                required: false,
                description: "Player role: 'client' (default) or 'server'.",
            },
            RouteArgument {
                name: "smokeSeconds",
                ty: "integer",
                required: false,
                description: "Stop the player after this many seconds, and fail when it ended before them.",
            },
            RouteArgument {
                name: "webPort",
                ty: "integer",
                required: false,
                description: "Local port a Web run serves on.",
            },
            RouteArgument {
                name: "noOpen",
                ty: "bool",
                required: false,
                description: "Do not open the default browser on a Web run.",
            },
            RouteArgument {
                name: "inspect",
                ty: "string",
                required: false,
                description: "Address the remote inspection listens on, such as 127.0.0.1:0.",
            },
        ],
        result: "null",
        refresh: &[],
        notes: &[
            "The job runs as long as the player does; cancelling it stops the player.",
            "A server run takes no smokeSeconds.",
        ],
        route: Route::Project(ProjectRoute::Run),
    },
];

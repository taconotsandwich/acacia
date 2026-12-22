pub mod api {
    pub const PROJECT_CHECK: &str = "Acacia.Project.Check";
    pub const PROJECT_DOCTOR: &str = "Acacia.Project.Doctor";
}

use crate::routes::{Route, RouteArgument, RouteKind, RouteScope, RouteSpec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectRoute {
    Check,
    Doctor,
}

/// The Project routes only the `acacia` command line serves.
pub static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        constant: "PROJECT_CHECK",
        api: api::PROJECT_CHECK,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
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
];

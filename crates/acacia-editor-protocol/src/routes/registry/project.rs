pub mod api {
    pub const PROJECT_CLEAN: &str = "Acacia.Project.Clean";
    pub const PROJECT_CHECK: &str = "Acacia.Project.Check";
    pub const PROJECT_DOCTOR: &str = "Acacia.Project.Doctor";
    pub const PROJECT_RUN: &str = "Acacia.Project.Run";
    pub const PROJECT_TEST_LIST: &str = "Acacia.Project.Test.List";
    pub const PROJECT_TEST_RUN: &str = "Acacia.Project.Test.Run";
    pub const PROJECT_PACKAGES_INSTALL: &str = "Acacia.Project.Packages.Install";
    pub const PROJECT_PACKAGES_ADD: &str = "Acacia.Project.Packages.Add";
    pub const PROJECT_PACKAGES_REMOVE: &str = "Acacia.Project.Packages.Remove";
    pub const PROJECT_PACKAGES_UPDATE: &str = "Acacia.Project.Packages.Update";
    pub const PROJECT_PACKAGES_LIST: &str = "Acacia.Project.Packages.List";
    pub const PROJECT_PACKAGES_OVERRIDE_PATH: &str = "Acacia.Project.Packages.OverridePath";
    pub const PROJECT_PACKAGES_NEW: &str = "Acacia.Project.Packages.New";
    pub const PROJECT_PACKAGES_PUBLISH: &str = "Acacia.Project.Packages.Publish";
}

use acacia_scripting_tools::RouteScope;

use crate::routes::{RefreshTarget, Route, RouteArgument, RouteKind, RouteRequirement, RouteSpec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectRoute {
    Clean,
    Check,
    Doctor,
    Run,
    TestList,
    TestRun,
    PackagesInstall,
    PackagesAdd,
    PackagesRemove,
    PackagesUpdate,
    PackagesList,
    PackagesOverridePath,
    PackagesNew,
    PackagesPublish,
}

/// The Project routes `acacia` runs in a process of its own for an open editor:
/// their work belongs to crates no editor links.
pub static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        constant: "PROJECT_CLEAN",
        api: api::PROJECT_CLEAN,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Project,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
        description: "Remove the products and caches of a project's builds.",
        arguments: &[
            RouteArgument {
                name: "id",
                ty: "string",
                required: false,
                description: "Canonical target-dev or target-release profile id, with a -server suffix for the server.",
            },
            RouteArgument {
                name: "role",
                ty: "string",
                required: false,
                description: "Clean only this role: 'client' or 'server'.",
            },
            RouteArgument {
                name: "target",
                ty: "string",
                required: false,
                description: "Clean only this target platform.",
            },
            RouteArgument {
                name: "profile",
                ty: "string",
                required: false,
                description: "Clean only this build profile: 'dev' or 'release'.",
            },
        ],
        result: "object { removed: list<string> }",
        refresh: &[RefreshTarget::Project, RefreshTarget::Console],
        notes: &[
            "Takes either an id or any of role, target and profile, and cleans everything when given none. \
             The result names the removed paths.",
        ],
        route: Route::Project(ProjectRoute::Clean),
    },
    RouteSpec {
        constant: "PROJECT_CHECK",
        api: api::PROJECT_CHECK,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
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
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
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
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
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
            RouteArgument {
                name: "plan",
                ty: "string",
                required: false,
                description: "Play plan of acacia.toml whose instances to run together on the host.",
            },
        ],
        result: "null",
        refresh: &[],
        notes: &[
            "The job runs as long as the player does; cancelling it stops the player.",
            "A server run takes no smokeSeconds.",
            "A plan run takes no target, role, webPort, noOpen or inspect.",
        ],
        route: Route::Project(ProjectRoute::Run),
    },
    RouteSpec {
        constant: "PROJECT_TEST_LIST",
        api: api::PROJECT_TEST_LIST,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "List a project's registered engine and Cargo Rust script tests.",
        arguments: &[
            RouteArgument {
                name: "suite",
                ty: "string: cargo | engine",
                required: false,
                description: "Select one suite: cargo (Rust script crate Cargo tests) or engine. Both when omitted.",
            },
            RouteArgument {
                name: "filter",
                ty: "string",
                required: false,
                description: "Select names or stable IDs containing this text (case-sensitive).",
            },
            RouteArgument {
                name: "tags",
                ty: "list<string>",
                required: false,
                description: "Require every one of these tags.",
            },
            RouteArgument {
                name: "ids",
                ty: "list<string>",
                required: false,
                description: "Select these exact stable IDs; one that was not discovered fails the call.",
            },
            RouteArgument {
                name: "buildTimeoutSecs",
                ty: "integer",
                required: false,
                description: "Maximum seconds per project image build, separate from authored case timeouts. \
                    Defaults to 1800.",
            },
            RouteArgument {
                name: "format",
                ty: "string: human | json | jsonl",
                required: false,
                description: "Print to standard output, or to the editor's Console, a table or a progress summary, \
                    JSON, or JSON Lines.",
            },
        ],
        result: "list<TestDescriptor>",
        refresh: &[],
        notes: &["Builds the project's test image to discover the tests."],
        route: Route::Project(ProjectRoute::TestList),
    },
    RouteSpec {
        constant: "PROJECT_TEST_RUN",
        api: api::PROJECT_TEST_RUN,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Run selected tests of a project in isolated sessions.",
        arguments: &[
            RouteArgument {
                name: "suite",
                ty: "string: cargo | engine",
                required: false,
                description: "Select one suite: cargo (Rust script crate Cargo tests) or engine. Both when omitted.",
            },
            RouteArgument {
                name: "filter",
                ty: "string",
                required: false,
                description: "Select names or stable IDs containing this text (case-sensitive).",
            },
            RouteArgument {
                name: "tags",
                ty: "list<string>",
                required: false,
                description: "Require every one of these tags.",
            },
            RouteArgument {
                name: "ids",
                ty: "list<string>",
                required: false,
                description: "Select these exact stable IDs; one that was not discovered fails the call.",
            },
            RouteArgument {
                name: "buildTimeoutSecs",
                ty: "integer",
                required: false,
                description: "Maximum seconds per project image build, separate from authored case timeouts. \
                    Defaults to 1800.",
            },
            RouteArgument {
                name: "host",
                ty: "string: app | editor | player",
                required: false,
                description: "Override the authored execution host.",
            },
            RouteArgument {
                name: "target",
                ty: "string: native | web | android | ios-simulator",
                required: false,
                description: "Execution target; Web and mobile targets use the packaged Player host. \
                    Defaults to native.",
            },
            RouteArgument {
                name: "managedRuntime",
                ty: "string: default | coreclr | nativeaot",
                required: false,
                description: "Managed Player runtime; an explicit selection uses a release build.",
            },
            RouteArgument {
                name: "device",
                ty: "string",
                required: false,
                description: "Android serial or iOS simulator UDID; required when several devices match.",
            },
            RouteArgument {
                name: "grantMicrophone",
                ty: "bool",
                required: false,
                description: "Grant microphone access after each mobile test app install; needs device.",
            },
            RouteArgument {
                name: "presentation",
                ty: "string: headless | offscreen | windowed",
                required: false,
                description: "Override the authored presentation mode.",
            },
            RouteArgument {
                name: "gpuAdapter",
                ty: "string: hardware | software",
                required: false,
                description: "Require a hardware or software GPU adapter; an unavailable adapter fails the case.",
            },
            RouteArgument {
                name: "artifactRoot",
                ty: "string",
                required: false,
                description: "Artifact folder. Defaults to caches/test-results/<run-id> in the project.",
            },
            RouteArgument {
                name: "contracts",
                ty: "string",
                required: false,
                description: "ValidationCatalog JSON file whose required contracts must have passing Covers cases.",
            },
            RouteArgument {
                name: "coverageReport",
                ty: "string",
                required: false,
                description: "Save contract claim coverage here; needs contracts. Defaults to \
                    <artifact-root>/coverage.json.",
            },
            RouteArgument {
                name: "jsonReport",
                ty: "string",
                required: false,
                description: "Also save the final JSON report at this path.",
            },
            RouteArgument {
                name: "junitReport",
                ty: "string",
                required: false,
                description: "Also save the final JUnit XML report at this path.",
            },
            RouteArgument {
                name: "updateBaselines",
                ty: "bool",
                required: false,
                description: "Explicitly create or replace authored selected-state snapshot baselines.",
            },
            RouteArgument {
                name: "format",
                ty: "string: human | json | jsonl",
                required: false,
                description: "Print to standard output, or to the editor's Console, a table or a progress summary, \
                    JSON, or JSON Lines.",
            },
        ],
        result: "object { run_id: string, discovered: u64, results: list<TestResult>, artifact_root: string, \
            contract_coverage?: ContractCoverage }",
        refresh: &[],
        notes: &[
            "The job fails when a selected test fails or a required contract has no passing test.",
            "Cancelling the job cancels the run.",
        ],
        route: Route::Project(ProjectRoute::TestRun),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_INSTALL",
        api: api::PROJECT_PACKAGES_INSTALL,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Install the packages of packages.lock into a project, resolving [packages] and writing \
            the lock when it is missing.",
        arguments: &[],
        result: "object { packages: list<object { name: string, version: string, source: string, commit: \
            string, localOverride: bool }> }",
        refresh: &[],
        notes: &["A package under a local override is not checked out."],
        route: Route::Project(ProjectRoute::PackagesInstall),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_ADD",
        api: api::PROJECT_PACKAGES_ADD,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Add a package dependency to a project's acacia.toml, then install.",
        arguments: &[
            RouteArgument {
                name: "nameOrUrl",
                ty: "string",
                required: true,
                description: "Git URL or package name, or a local path with path.",
            },
            RouteArgument {
                name: "tag",
                ty: "string",
                required: false,
                description: "Pin to this git tag.",
            },
            RouteArgument {
                name: "branch",
                ty: "string",
                required: false,
                description: "Track this git branch. Defaults to main.",
            },
            RouteArgument {
                name: "path",
                ty: "bool",
                required: false,
                description: "Treat nameOrUrl as a local path.",
            },
        ],
        result: "object { added: string, packages: list<object { name: string, version: string, source: \
            string, commit: string, localOverride: bool }> }",
        refresh: &[],
        notes: &[],
        route: Route::Project(ProjectRoute::PackagesAdd),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_REMOVE",
        api: api::PROJECT_PACKAGES_REMOVE,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Remove a package dependency from a project, refusing one another package depends on.",
        arguments: &[RouteArgument {
            name: "name",
            ty: "string",
            required: true,
            description: "Package name to remove.",
        }],
        result: "object { removed: string }",
        refresh: &[],
        notes: &[],
        route: Route::Project(ProjectRoute::PackagesRemove),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_UPDATE",
        api: api::PROJECT_PACKAGES_UPDATE,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Resolve a project's packages again, write packages.lock and install.",
        arguments: &[RouteArgument {
            name: "name",
            ty: "string",
            required: false,
            description: "Update only this package. Every package when omitted.",
        }],
        result: "object { updated: string | null, packages: list<object { name: string, version: string, \
            source: string, commit: string, localOverride: bool }> }",
        refresh: &[],
        notes: &[],
        route: Route::Project(ProjectRoute::PackagesUpdate),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_LIST",
        api: api::PROJECT_PACKAGES_LIST,
        kind: RouteKind::Query,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "List the packages of a project's packages.lock.",
        arguments: &[],
        result: "object { locked: bool, packages: list<object { name: string, version: string, source: \
            string, commit: string, localOverride: bool }> }",
        refresh: &[],
        notes: &["locked is false when the project has no packages.lock."],
        route: Route::Project(ProjectRoute::PackagesList),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_OVERRIDE_PATH",
        api: api::PROJECT_PACKAGES_OVERRIDE_PATH,
        kind: RouteKind::Query,
        scope: RouteScope::Project,
        requirements: &[RouteRequirement::OpenProject],
        agent: true,
        off_thread: false,
        description: "Name the machine-local package override file of a project.",
        arguments: &[RouteArgument {
            name: "create",
            ty: "bool",
            required: false,
            description: "Create an empty override file when there is none.",
        }],
        result: "object { path: string }",
        refresh: &[],
        notes: &[],
        route: Route::Project(ProjectRoute::PackagesOverridePath),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_NEW",
        api: api::PROJECT_PACKAGES_NEW,
        kind: RouteKind::Command,
        scope: RouteScope::Project,
        requirements: &[],
        agent: true,
        off_thread: false,
        description: "Create a package scaffold and its git repository in the working directory.",
        arguments: &[RouteArgument {
            name: "name",
            ty: "string",
            required: true,
            description: "Package name, also the folder name.",
        }],
        result: "command result",
        refresh: &[],
        notes: &[],
        route: Route::Project(ProjectRoute::PackagesNew),
    },
    RouteSpec {
        constant: "PROJECT_PACKAGES_PUBLISH",
        api: api::PROJECT_PACKAGES_PUBLISH,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        requirements: &[],
        agent: false,
        off_thread: false,
        description: "Bump a package's version, commit, tag v<version> and push.",
        arguments: &[
            RouteArgument {
                name: "package",
                ty: "string",
                required: false,
                description: "Package folder. Defaults to the working directory.",
            },
            RouteArgument {
                name: "version",
                ty: "string",
                required: true,
                description: "Version to publish (semver).",
            },
        ],
        result: "object { name: string, version: string, pushed: bool }",
        refresh: &[],
        notes: &["Only the push may fail; the job then succeeds with pushed false."],
        route: Route::Project(ProjectRoute::PackagesPublish),
    },
];

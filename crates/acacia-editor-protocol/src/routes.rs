mod error;
mod live;
mod registry;
mod route_type;
mod similar;
pub mod undoable;

use std::collections::BTreeMap;

use crate::EditorHostValue;

pub use error::RouteArgumentError;
pub use route_type::{RouteField, RouteType};

pub use live::{LightingBakeAction, LiveArguments, PlayAction, TimelineScrubAction, validate_live_arguments};
pub use registry::{
    AgenticRoute, ApplicationRoute, AssetsRoute, AuthoringRoute, BuildRoute, DiagnosticsRoute, HeadlessRoute,
    HostRoute, InspectionRoute, JobsRoute, LauncherRoute, ManagedEditorRoute, PackagesRoute, ROUTE_GROUPS, UndoRoute,
    WorldDocumentRoute, WorldRoute, api,
};
pub use similar::{closest_routes_hint, similar_routes};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteKind {
    Query,
    Command,
    CommandValue,
    /// A command whose work goes on after it answers: the reply carries the
    /// `jobId` to follow through `Session.Jobs.List`, or a null id when the
    /// surface finished the work before answering.
    Job,
}

/// What a route acts on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteScope {
    /// A project folder, open in an editor or not.
    Project,
    /// The launcher's own state and the editors it starts.
    Launcher,
    /// The state of one open project, in a headed or a headless editor.
    Session,
    /// The windows of a headed editor.
    Window,
}

impl RouteScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Launcher => "launcher",
            Self::Session => "session",
            Self::Window => "window",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteSurface {
    Host,
    Live,
    Managed,
    Agentic,
    Cli,
}

impl RouteSurface {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Live => "live",
            Self::Managed => "managed",
            Self::Agentic => "agentic",
            Self::Cli => "cli",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteRequirement {
    OpenProject,
    ActiveWorld,
    RuntimeBackend,
    VisibleEditor,
    Viewport,
    GameView,
    ActivePlaySession,
    SelectedTimeline,
    ComponentManifest,
    CompiledScripts,
    DataManifest,
    EnginePackage(&'static str),
    AnyEnginePackage(&'static [&'static str]),
}

impl RouteRequirement {
    fn descriptor(self) -> EditorHostValue {
        match self {
            Self::OpenProject => "open-project".into(),
            Self::ActiveWorld => "active-world".into(),
            Self::RuntimeBackend => "runtime-backend".into(),
            Self::VisibleEditor => "visible-editor".into(),
            Self::Viewport => "viewport".into(),
            Self::GameView => "game-view".into(),
            Self::ActivePlaySession => "active-play-session".into(),
            Self::SelectedTimeline => "selected-timeline".into(),
            Self::ComponentManifest => "component-manifest".into(),
            Self::CompiledScripts => "compiled-scripts".into(),
            Self::DataManifest => "data-manifest".into(),
            Self::EnginePackage(package) => package.into(),
            Self::AnyEnginePackage(packages) => object([(
                "anyEnginePackage",
                EditorHostValue::List(packages.iter().map(|package| EditorHostValue::from(*package)).collect()),
            )]),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefreshTarget {
    Project,
    World,
    Assets,
    Selection,
    Inspector,
    Console,
    PlayState,
    Scripts,
    Jobs,
    Packages,
    Viewport,
    GameView,
    Dock,
    Timeline,
    Graph,
    History,
}

impl RefreshTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::World => "world",
            Self::Assets => "assets",
            Self::Selection => "selection",
            Self::Inspector => "inspector",
            Self::Console => "console",
            Self::PlayState => "play-state",
            Self::Scripts => "scripts",
            Self::Jobs => "jobs",
            Self::Packages => "packages",
            Self::Viewport => "viewport",
            Self::GameView => "game-view",
            Self::Dock => "dock",
            Self::Timeline => "timeline",
            Self::Graph => "graph",
            Self::History => "history",
        }
    }
}

impl RouteKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Command => "command",
            Self::CommandValue => "command+value",
            Self::Job => "job",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveRoute {
    BuildPlayer,
    BuildPipelineClean,
    ViewportRenderFrame,
    GameViewRenderFrame,
    GameViewPlay,
    GameViewSendText,
    GameViewSendInput,
    GameViewInputState,
    DockSelectPanel,
    BuildScripts,
    BakeReflectionProbes,
    BakeSceneLighting,
    CancelJob,
    ReloadScripts,
    SelectAsset,
    TimelineScrub,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteBinding {
    Host(HostRoute),
    Live(LiveRoute),
    Override {
        host: HostRoute,
        live: LiveRoute,
    },
    /// C# editor code serves it.
    Managed(ManagedEditorRoute),
    Agentic(AgenticRoute),
    /// The `acacia` command line runs it in its own process; no editor serves it.
    Cli,
}

impl RouteBinding {
    pub const fn host(self) -> Option<HostRoute> {
        match self {
            Self::Host(route) | Self::Override { host: route, .. } => Some(route),
            Self::Live(_) | Self::Managed(_) | Self::Agentic(_) | Self::Cli => None,
        }
    }

    pub const fn live(self) -> Option<LiveRoute> {
        match self {
            Self::Live(route) | Self::Override { live: route, .. } => Some(route),
            Self::Host(_) | Self::Managed(_) | Self::Agentic(_) | Self::Cli => None,
        }
    }

    pub const fn agentic(self) -> Option<AgenticRoute> {
        match self {
            Self::Agentic(route) => Some(route),
            Self::Host(_) | Self::Live(_) | Self::Override { .. } | Self::Managed(_) | Self::Cli => None,
        }
    }

    pub const fn surfaces(self) -> &'static [RouteSurface] {
        match self {
            Self::Host(_) => &[RouteSurface::Host],
            Self::Live(_) => &[RouteSurface::Live],
            Self::Override { .. } => &[RouteSurface::Host, RouteSurface::Live],
            Self::Managed(_) => &[RouteSurface::Managed],
            Self::Agentic(_) => &[RouteSurface::Agentic],
            Self::Cli => &[RouteSurface::Cli],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteArgument {
    pub name: &'static str,
    pub ty: &'static str,
    pub required: bool,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteId {
    pub constant: &'static str,
    pub api: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageRoute {
    pub package: &'static str,
    pub operation: &'static str,
}

pub struct PackageRouteGroup {
    pub order: usize,
    pub routes: &'static [RouteSpec],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteSpec {
    pub constant: &'static str,
    pub api: &'static str,
    pub kind: RouteKind,
    pub scope: RouteScope,
    pub requirements: &'static [RouteRequirement],
    pub description: &'static str,
    pub arguments: &'static [RouteArgument],
    pub result: &'static str,
    pub refresh: &'static [RefreshTarget],
    pub notes: &'static [&'static str],
    pub binding: RouteBinding,
}

impl RouteSpec {
    pub const fn id(&self) -> RouteId {
        RouteId {
            constant: self.constant,
            api: self.api,
        }
    }

    pub fn descriptor(self) -> EditorHostValue {
        object([
            ("api", self.api.into()),
            ("kind", self.kind.as_str().into()),
            ("scope", self.scope.as_str().into()),
            ("surfaces", labels(self.binding.surfaces(), RouteSurface::as_str)),
            (
                "requirements",
                EditorHostValue::List(
                    self.requirements
                        .iter()
                        .map(|requirement| requirement.descriptor())
                        .collect(),
                ),
            ),
            ("description", self.description.into()),
            (
                "arguments",
                EditorHostValue::List(
                    self.arguments
                        .iter()
                        .map(|argument| {
                            object([
                                ("name", argument.name.into()),
                                ("type", argument.ty.into()),
                                ("required", argument.required.into()),
                                ("description", argument.description.into()),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("result", self.result.into()),
            ("refresh", labels(self.refresh, RefreshTarget::as_str)),
            ("notes", strings(self.notes)),
        ])
    }
}

pub fn route_specs() -> impl Iterator<Item = &'static RouteSpec> {
    ROUTE_GROUPS.iter().flat_map(|group| group.iter())
}

pub fn route_ids() -> impl Iterator<Item = RouteId> {
    route_specs()
        .map(RouteSpec::id)
        .chain(registry::builtin_route_ids().iter().copied())
}

pub fn route_spec(api: &str) -> Option<&'static RouteSpec> {
    route_specs().find(|spec| spec.api == api)
}

pub fn agentic_route_specs() -> &'static [RouteSpec] {
    registry::agentic_routes()
}

pub fn agentic_route_spec(api: &str) -> Option<&'static RouteSpec> {
    agentic_route_specs().iter().find(|spec| spec.api == api)
}

pub fn agentic_route(api: &str) -> Option<AgenticRoute> {
    agentic_route_spec(api).and_then(|spec| spec.binding.agentic())
}

pub fn route_count() -> usize {
    ROUTE_GROUPS.iter().map(|group| group.len()).sum()
}

/// A digest of every route descriptor in registry order. It changes whenever a
/// route is added, removed, renamed or changes its arguments, result or
/// requirements, so a driver that holds route names or schemas from an earlier
/// `list` compares it to notice that the registry moved.
pub fn registry_fingerprint() -> String {
    // 64-bit FNV-1a over each descriptor's JSON: stable across builds and
    // toolchains, unlike the standard library's hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for spec in route_specs() {
        let descriptor = serde_json::to_vec(&spec.descriptor()).expect("route descriptors are plain JSON");
        for byte in descriptor.iter().chain(b"\n") {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// The reply of every [`RouteKind::Job`] route: the job to follow, or null when
/// the work already finished, and what starting it said.
pub fn job_start_value(job_id: Option<u64>, message: impl Into<String>) -> EditorHostValue {
    object([
        ("jobId", job_id.map_or(EditorHostValue::Null, EditorHostValue::U64)),
        ("message", EditorHostValue::String(message.into())),
    ])
}

/// The reply of a [`RouteKind::Job`] route whose work finished before it
/// answered, with what the job would have left as its result.
pub fn job_finished_value(message: impl Into<String>, result: EditorHostValue) -> EditorHostValue {
    object([
        ("jobId", EditorHostValue::Null),
        ("message", EditorHostValue::String(message.into())),
        ("result", result),
    ])
}

pub fn validate_argument_shape(
    spec: &RouteSpec,
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<(), RouteArgumentError> {
    if let Some(name) = arguments
        .keys()
        .find(|name| !spec.arguments.iter().any(|argument| argument.name == *name))
    {
        return Err(RouteArgumentError::UnknownArgument {
            api: spec.api,
            argument: name.clone(),
        });
    }
    if let Some(argument) = spec
        .arguments
        .iter()
        .find(|argument| argument.required && !arguments.contains_key(argument.name))
    {
        return Err(RouteArgumentError::MissingRequiredArgument {
            api: spec.api,
            argument: argument.name,
        });
    }
    Ok(())
}

/// Check `arguments` against the types `spec` declares, on top of their shape.
/// A route's own checks still answer whoever calls it directly, with messages that
/// know more about it than a type does; this lets an invocation refuse a whole
/// batch before any step runs.
pub fn validate_argument_types(
    spec: &RouteSpec,
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<(), RouteArgumentError> {
    validate_argument_shape(spec, arguments)?;
    for argument in spec.arguments {
        let Some(value) = arguments.get(argument.name) else {
            continue;
        };
        // Passing null for an optional argument is leaving it out.
        if !argument.required && matches!(value, EditorHostValue::Null) {
            continue;
        }
        if !RouteType::parse(argument.ty).accepts(value) {
            return Err(RouteArgumentError::InvalidArgumentType {
                api: spec.api,
                argument: argument.name,
                expected: argument.ty,
            });
        }
    }
    Ok(())
}

/// The optional tool id of an ActiveTool request, after checking its viewport id.
pub fn viewport_active_tool_value(
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<&str>, RouteArgumentError> {
    if !arguments
        .get("id")
        .and_then(EditorHostValue::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return Err(RouteArgumentError::MissingActiveToolViewportId);
    }
    match arguments.get("value") {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|id| !id.is_empty())
            .map(Some)
            .ok_or(RouteArgumentError::InvalidActiveToolValue),
    }
}

fn strings(values: &'static [&'static str]) -> EditorHostValue {
    EditorHostValue::List(values.iter().map(|value| (*value).into()).collect())
}

fn labels<T: Copy>(values: &'static [T], label: fn(T) -> &'static str) -> EditorHostValue {
    EditorHostValue::List(values.iter().map(|value| label(*value).into()).collect())
}

fn object<const N: usize>(entries: [(&str, EditorHostValue); N]) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

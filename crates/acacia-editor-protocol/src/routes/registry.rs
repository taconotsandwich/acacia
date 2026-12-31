/// Declares a group of routes: the enum that names them, their `api`
/// constants and their specs. The group is `in` the [`Route`] variant that
/// holds its enum or, for the routes of an engine package, in that package. A
/// route answers on the session thread unless it says `off_thread: true`.
#[macro_export]
macro_rules! route_group {
    (@route $package:literal, $route:ident, $variant:ident) => {
        $crate::routes::Route::Package($crate::routes::PackageRoute {
            package: $package,
            operation: stringify!($variant),
        })
    };
    (@route $group:ident, $route:ident, $variant:ident) => {
        $crate::routes::Route::$group($route::$variant)
    };
    (@off_thread) => {
        false
    };
    (@off_thread $off_thread:literal) => {
        $off_thread
    };
    (
        pub enum $route:ident in $group:tt;
        pub static $routes:ident;
        $(
            $constant:ident => $variant:ident {
                api: $api:literal,
                kind: $kind:ident,
                scope: $scope:ident,
                agent: $agent:literal,
                $(off_thread: $off_thread:literal,)?
                description: $description:literal,
                arguments: [
                    $(($argument:literal, $ty:literal, $required:literal, $argument_description:literal)),* $(,)?
                ],
                result: $result:literal,
                requirements: [$($requirement:expr),* $(,)?],
                refresh: [$($refresh:expr),* $(,)?],
                notes: [$($note:expr),* $(,)?],
            }
        )*
    ) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $route {
            $($variant),*
        }

        impl $route {
            pub fn from_operation(operation: &str) -> Option<Self> {
                match operation {
                    $(stringify!($variant) => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }

        pub mod api {
            $(pub const $constant: &str = $api;)*
        }

        pub static $routes: &[$crate::routes::RouteSpec] = &[
            $(
                $crate::routes::RouteSpec {
                    constant: stringify!($constant),
                    api: api::$constant,
                    kind: $crate::routes::RouteKind::$kind,
                    scope: $crate::__private::RouteScope::$scope,
                    agent: $agent,
                    off_thread: $crate::route_group!(@off_thread $($off_thread)?),
                    requirements: &[$($requirement),*],
                    description: $description,
                    arguments: &[
                        $(
                            $crate::routes::RouteArgument {
                                name: $argument,
                                ty: $ty,
                                required: $required,
                                description: $argument_description,
                            },
                        )*
                    ],
                    result: $result,
                    refresh: &[$($refresh),*],
                    notes: &[$($note),*],
                    route: $crate::route_group!(@route $group, $route, $variant),
                },
            )*
        ];
    };
}

mod agentic;
mod application;
mod assets;
mod authoring;
mod build;
mod builtin;
mod diagnostics;
mod headless;
mod inspection;
mod launcher;
mod live;
mod managed_editor;
mod packages;
mod project;
mod undo;
mod world;
mod world_document;

pub use agentic::AgenticRoute;
pub use application::ApplicationRoute;
pub use assets::AssetsRoute;
pub use authoring::AuthoringRoute;
pub use build::BuildRoute;
pub use builtin::BuiltinRoute;
pub use diagnostics::DiagnosticsRoute;
pub use headless::HeadlessRoute;
pub use inspection::InspectionRoute;
pub use launcher::LauncherRoute;
pub use managed_editor::ManagedEditorRoute;
pub use packages::PackagesRoute;
pub use project::ProjectRoute;
pub use undo::UndoRoute;
pub use world::WorldRoute;
pub use world_document::WorldDocumentRoute;

pub(super) const fn agentic_routes() -> &'static [super::RouteSpec] {
    agentic::ROUTES
}

/// Which route a spec declares, for the code that serves it to match. It says
/// nothing about who serves the route: each host does that for itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Headless(HeadlessRoute),
    Application(ApplicationRoute),
    Authoring(AuthoringRoute),
    Build(BuildRoute),
    Packages(PackagesRoute),
    WorldDocument(WorldDocumentRoute),
    Launcher(LauncherRoute),
    Assets(AssetsRoute),
    Undo(UndoRoute),
    World(WorldRoute),
    Inspection(InspectionRoute),
    Diagnostics(DiagnosticsRoute),
    Live(super::LiveRoute),
    ManagedEditor(ManagedEditorRoute),
    Project(ProjectRoute),
    Builtin(BuiltinRoute),
    Agentic(AgenticRoute),
    Package(super::PackageRoute),
}

pub mod api {
    pub use super::agentic::api::{AGENTIC_LIST, AGENTIC_OBSERVE, AGENTIC_RUN};
    pub use super::application::api::{
        EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE, EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE,
        EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE, EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE,
        EDITOR_SESSION_APPLICATION_PLAY_STATE_SNAPSHOT, EDITOR_SESSION_APPLICATION_RENDER_FRAME,
        EDITOR_SESSION_APPLICATION_SAVE_ALL, EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD,
        EDITOR_SESSION_APPLICATION_SEND_COMMAND, EDITOR_SESSION_APPLICATION_SEND_INPUT,
        EDITOR_SESSION_APPLICATION_SEND_POINTER, EDITOR_SESSION_APPLICATION_STEP_FRAME,
        EDITOR_SESSION_APPLICATION_SUMMARY, EDITOR_SESSION_PLAY_CHOOSE_PLAN, EDITOR_SESSION_PLAY_COMMAND,
        EDITOR_SESSION_PLAY_FOCUS, EDITOR_SESSION_PLAY_INSPECT, EDITOR_SESSION_PLAY_PLANS, EDITOR_SESSION_PLAY_SESSION,
        EDITOR_WINDOW_APPLICATION_REPAINT_ALL,
    };
    pub use super::assets::api::{
        EDITOR_SESSION_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS, EDITOR_SESSION_ASSETS_CREATE_ANIMATION_CLIP,
        EDITOR_SESSION_ASSETS_CREATE_DATA_ASSET, EDITOR_SESSION_ASSETS_CREATE_FOLDER,
        EDITOR_SESSION_ASSETS_CREATE_MATERIAL, EDITOR_SESSION_ASSETS_CREATE_PRIMITIVE_MESH,
        EDITOR_SESSION_ASSETS_CREATE_TIMELINE, EDITOR_SESSION_ASSETS_DELETE, EDITOR_SESSION_ASSETS_DELETE_FOLDER,
        EDITOR_SESSION_ASSETS_EDIT_FIELDS, EDITOR_SESSION_ASSETS_GET_ASSET, EDITOR_SESSION_ASSETS_GET_ASSET_AT_PATH,
        EDITOR_SESSION_ASSETS_GET_ASSETS, EDITOR_SESSION_ASSETS_GET_DEPENDENCIES, EDITOR_SESSION_ASSETS_GET_FOLDERS,
        EDITOR_SESSION_ASSETS_GET_LABELS, EDITOR_SESSION_ASSETS_GET_PATH, EDITOR_SESSION_ASSETS_GET_PREVIEW,
        EDITOR_SESSION_ASSETS_GET_SOURCE_REVISION, EDITOR_SESSION_ASSETS_MOVE, EDITOR_SESSION_ASSETS_READ_BYTES,
        EDITOR_SESSION_ASSETS_REFRESH, EDITOR_SESSION_ASSETS_RENAME, EDITOR_SESSION_ASSETS_SEARCH,
        EDITOR_SESSION_ASSETS_SET_FIELD, EDITOR_SESSION_ASSETS_SET_LABELS, EDITOR_SESSION_ASSETS_START_ASSET_EDITING,
        EDITOR_SESSION_ASSETS_STOP_ASSET_EDITING, EDITOR_SESSION_ASSETS_WRITE_BYTES,
        EDITOR_SESSION_NODE_ASSETS_SET_NODE_FIELD, PROJECT_IMPORT,
    };
    pub use super::authoring::api::{
        EDITOR_WINDOW_TOOLS_SET_ACTIVE, EDITOR_WINDOW_VIEWPORT_ACTIVE_TOOL, EDITOR_WINDOW_VIEWPORT_SNAP_SETTINGS,
    };
    pub use super::build::api::{
        EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD, EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
        EDITOR_SESSION_SCRIPTING_SET_SCRIPT_CHANGE_POLICY, EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD,
        PROJECT_SCRIPTS_CREATE,
    };
    pub use super::builtin::api::{
        EDITOR_SESSION_CLOSE, EDITOR_SESSION_JOBS_CANCEL, EDITOR_SESSION_STATUS, PROJECT_JOBS_READ_ARTIFACT,
    };
    pub use super::diagnostics::api::{
        EDITOR_SESSION_CONSOLE_CLEAR, EDITOR_SESSION_CONSOLE_EXECUTE, EDITOR_SESSION_CONSOLE_GET_COMMANDS,
        EDITOR_SESSION_CONSOLE_GET_ENTRIES, EDITOR_SESSION_CONSOLE_SET_CLEAR_ON_PLAY,
        EDITOR_SESSION_CONSOLE_SET_COLLAPSE_ENABLED, EDITOR_SESSION_CONSOLE_SET_ERROR_PAUSE_ENABLED,
        EDITOR_SESSION_PROFILER_CLEAR, EDITOR_SESSION_PROFILER_CONFIG, EDITOR_SESSION_PROFILER_EXPORT_CHROME_TRACE,
        EDITOR_SESSION_PROFILER_GET_FRAME, EDITOR_SESSION_PROFILER_GET_FRAMES, EDITOR_SESSION_PROFILER_GET_SNAPSHOT,
        EDITOR_SESSION_PROFILER_PAUSE, EDITOR_SESSION_PROFILER_RESUME, EDITOR_SESSION_PROFILER_TARGET,
    };
    pub use super::headless::api::EDITOR_SESSION_SNAPSHOT;
    pub use super::inspection::api::{
        EDITOR_SESSION_INSPECTOR_ARRAY_EDIT, EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
        EDITOR_SESSION_INSPECTOR_ATTACH_SCRIPT, EDITOR_SESSION_INSPECTOR_DETACH_SCRIPT,
        EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_COMPONENTS, EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_SCRIPTS,
        EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS, EDITOR_SESSION_INSPECTOR_GET_VALUE,
        EDITOR_SESSION_INSPECTOR_INSPECT, EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT,
        EDITOR_SESSION_INSPECTOR_RESET_COMPONENT, EDITOR_SESSION_INSPECTOR_REVERT_ALL,
        EDITOR_SESSION_INSPECTOR_REVERT_PROPERTY, EDITOR_SESSION_INSPECTOR_SET_SECTION_ENABLED,
        EDITOR_SESSION_INSPECTOR_SET_VALUE, EDITOR_SESSION_SETTINGS_PAGE_EDIT_FIELDS,
        EDITOR_SESSION_SETTINGS_PAGE_GET_REVISION, EDITOR_SESSION_SETTINGS_PAGE_VALUE,
    };
    pub use super::launcher::api::{
        LAUNCHER_EDITOR_START, LAUNCHER_FOCUS, LAUNCHER_PACKAGES_CREATE, LAUNCHER_PROJECTS_CHECK,
        LAUNCHER_PROJECTS_CLEAR_RECENT, LAUNCHER_PROJECTS_CREATE, LAUNCHER_PROJECTS_LIST, LAUNCHER_PROJECTS_REGISTER,
        LAUNCHER_PROJECTS_REMOVE, LAUNCHER_PROJECTS_RENAME, LAUNCHER_SETTINGS_GET, LAUNCHER_SETTINGS_SET,
    };
    pub use super::live::api::{
        EDITOR_SESSION_GAME_VIEW_RENDER_FRAME, EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS,
        EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS, EDITOR_SESSION_VIEWPORT_RENDER_FRAME, EDITOR_WINDOW_ASSETS_SELECT,
        EDITOR_WINDOW_DOCK_SELECT_PANEL, EDITOR_WINDOW_GAME_VIEW_INPUT_STATE, EDITOR_WINDOW_GAME_VIEW_PLAY,
        EDITOR_WINDOW_GAME_VIEW_SEND_INPUT, EDITOR_WINDOW_GAME_VIEW_SEND_TEXT, EDITOR_WINDOW_TIMELINE_SCRUB,
        EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE, PROJECT_BUILD, PROJECT_LIGHTING_BAKE, PROJECT_SCRIPTS_BUILD,
    };
    pub use super::managed_editor::api::{
        EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE, EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS,
        EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS, EDITOR_WINDOW_COMMANDS_EXECUTE,
        EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS, EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS,
        EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS, EDITOR_WINDOW_COMMANDS_SEARCH,
        EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES, EDITOR_WINDOW_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS,
        EDITOR_WINDOW_TOOLS_GET_REGISTERED_TOOLS, EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE,
        EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS, EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS,
        EDITOR_WINDOW_WINDOWS_CLOSE, EDITOR_WINDOW_WINDOWS_OPEN, EDITOR_WINDOW_WINDOWS_OPEN_NEW,
        EDITOR_WINDOW_WINDOWS_REPAINT, EDITOR_WINDOW_WINDOWS_TRY_FIND,
    };
    pub use super::packages::api::{PROJECT_ENGINE_PACKAGES_LIST, PROJECT_ENGINE_PACKAGES_SET_ENABLED, PROJECT_RENAME};
    pub use super::project::api::{
        PROJECT_CHECK, PROJECT_CLEAN, PROJECT_DOCTOR, PROJECT_PACKAGES_ADD, PROJECT_PACKAGES_INSTALL,
        PROJECT_PACKAGES_LIST, PROJECT_PACKAGES_OVERRIDE_PATH, PROJECT_PACKAGES_PUBLISH, PROJECT_PACKAGES_REMOVE,
        PROJECT_PACKAGES_UPDATE, PROJECT_RUN, PROJECT_TEST_LIST, PROJECT_TEST_RUN,
    };
    pub use super::undo::api::{
        EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE, EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE,
        EDITOR_SESSION_UNDO_CAN_REDO, EDITOR_SESSION_UNDO_CAN_UNDO, EDITOR_SESSION_UNDO_CLEAR,
        EDITOR_SESSION_UNDO_END_OPERATION_SCOPE, EDITOR_SESSION_UNDO_EXECUTE, EDITOR_SESSION_UNDO_NEXT_REDO_LABEL,
        EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL, EDITOR_SESSION_UNDO_RECORD, EDITOR_SESSION_UNDO_REDO,
        EDITOR_SESSION_UNDO_UNDO,
    };
    pub use super::world::api::{
        EDITOR_SESSION_NODE_ASSETS_CREATE_NODE_ASSET, EDITOR_SESSION_NODE_ASSETS_INSTANTIATE,
        EDITOR_SESSION_SELECTION_ACTIVE, EDITOR_SESSION_SELECTION_CLEAR, EDITOR_SESSION_SELECTION_NODES,
        EDITOR_SESSION_SELECTION_SET, EDITOR_SESSION_WORLD_INSPECTOR_SET_COMPONENT_FIELD,
        EDITOR_SESSION_WORLD_INSPECTOR_SET_SCRIPT_FIELD, EDITOR_SESSION_WORLD_NODES_CAPTURE,
        EDITOR_SESSION_WORLD_NODES_CREATE_NODE, EDITOR_SESSION_WORLD_NODES_DELETE,
        EDITOR_SESSION_WORLD_NODES_DUPLICATE, EDITOR_SESSION_WORLD_NODES_FIND_ALL_BY_NAME,
        EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME, EDITOR_SESSION_WORLD_NODES_GET_CHILDREN,
        EDITOR_SESSION_WORLD_NODES_GET_NODE, EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES,
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D, EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
        EDITOR_SESSION_WORLD_NODES_RENAME, EDITOR_SESSION_WORLD_NODES_REORDER, EDITOR_SESSION_WORLD_NODES_REPARENT,
        EDITOR_SESSION_WORLD_NODES_SET_ENABLED, EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM2D,
        EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM3D,
    };
    pub use super::world_document::api::{
        EDITOR_SESSION_WORLD_DOCUMENT_CLOSE, EDITOR_SESSION_WORLD_DOCUMENT_CURRENT,
        EDITOR_SESSION_WORLD_DOCUMENT_IS_DIRTY, EDITOR_SESSION_WORLD_DOCUMENT_NAME, EDITOR_SESSION_WORLD_DOCUMENT_NEW,
        EDITOR_SESSION_WORLD_DOCUMENT_OPEN, EDITOR_SESSION_WORLD_DOCUMENT_PATH, EDITOR_SESSION_WORLD_DOCUMENT_ROOTS,
        EDITOR_SESSION_WORLD_DOCUMENT_SAVE, EDITOR_SESSION_WORLD_DOCUMENT_SAVE_AS,
    };
}

type RouteSlice = &'static [super::RouteSpec];

/// Cuts a core group just before the route named `api`, so a package group
/// can register between the two pieces.
fn split_before(routes: RouteSlice, api: &str) -> (RouteSlice, RouteSlice) {
    let at = routes
        .iter()
        .position(|spec| spec.api == api)
        .unwrap_or_else(|| panic!("the route group has no route {api}"));
    routes.split_at(at)
}

pub static ROUTE_GROUPS: std::sync::LazyLock<Vec<RouteSlice>> = std::sync::LazyLock::new(|| {
    // Package authoring groups register at 20, 22 and 25, preserving their
    // positions around the editor tool routes, and the tilemap3d asset group
    // at 75, after the asset editing routes.
    let (assets_head, assets_rest) = split_before(assets::ROUTES, api::EDITOR_SESSION_ASSETS_CREATE_ANIMATION_CLIP);
    let (assets_middle, assets_tail) = split_before(assets_rest, api::EDITOR_SESSION_ASSETS_START_ASSET_EDITING);
    let mut groups = vec![
        (0, headless::ROUTES),
        (10, application::ROUTES),
        (24, authoring::ROUTES),
        (30, build::ROUTES),
        (40, packages::ROUTES),
        (50, world_document::ROUTES),
        (60, launcher::ROUTES),
        (70, assets_head),
        (72, assets_middle),
        (74, assets_tail),
        (80, undo::ROUTES),
        (90, world::ROUTES),
        (100, inspection::ROUTES),
        (110, diagnostics::ROUTES),
        (150, live::ROUTES),
        (155, managed_editor::ROUTES),
        (160, project::ROUTES),
        (170, builtin::ROUTES),
    ];
    groups.extend(
        crate::editor_registry()
            .entries::<super::PackageRouteGroup>()
            .iter()
            .map(|group| (group.order, group.routes)),
    );
    groups.sort_by_key(|(order, _)| *order);
    groups.into_iter().map(|(_, routes)| routes).collect()
});

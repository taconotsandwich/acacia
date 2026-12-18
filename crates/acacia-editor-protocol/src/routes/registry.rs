#[macro_export]
macro_rules! route_group {
    (
        pub enum $route:ident;
        pub static $routes:ident;
        $(
            $constant:ident => $variant:ident {
                api: $api:literal,
                kind: $kind:ident,
                binding: $binding:expr,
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
                    binding: $binding,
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
mod diagnostics;
mod headless;
mod inspection;
mod jobs;
mod launcher;
mod live;
mod managed;
mod packages;
mod undo;
mod world;
mod world_document;

pub use agentic::AgenticRoute;
pub use application::ApplicationRoute;
pub use assets::AssetsRoute;
pub use authoring::AuthoringRoute;
pub use build::BuildRoute;
pub use diagnostics::DiagnosticsRoute;
pub use headless::HeadlessRoute;
pub use inspection::InspectionRoute;
pub use jobs::JobsRoute;
pub use launcher::LauncherRoute;
pub use packages::PackagesRoute;
pub use undo::UndoRoute;
pub use world::WorldRoute;
pub use world_document::WorldDocumentRoute;

pub(super) const fn agentic_routes() -> &'static [super::RouteSpec] {
    agentic::ROUTES
}

pub(super) const fn managed_route_ids() -> &'static [super::RouteId] {
    managed::ROUTE_IDS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRoute {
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
    Jobs(JobsRoute),
    Package(super::PackageRoute),
}

pub mod api {
    pub use super::agentic::api::{AGENTIC_LIST, AGENTIC_OBSERVE, AGENTIC_RUN, AGENTIC_SESSION, AGENTIC_STOP};
    pub use super::application::api::{
        EDITOR_APPLICATION_ENTER_PLAY_MODE, EDITOR_APPLICATION_EXIT_PLAY_MODE, EDITOR_APPLICATION_PAUSE_PLAY_MODE,
        EDITOR_APPLICATION_PLAY_INSPECT, EDITOR_APPLICATION_PLAY_INSPECTION_COMMAND,
        EDITOR_APPLICATION_PLAY_INSPECTION_SESSION, EDITOR_APPLICATION_PLAY_MODE_STATE,
        EDITOR_APPLICATION_PLAY_STATE_SNAPSHOT, EDITOR_APPLICATION_RENDER_FRAME, EDITOR_APPLICATION_REPAINT_ALL,
        EDITOR_APPLICATION_SAVE_ALL, EDITOR_APPLICATION_SAVE_CURRENT_WORLD, EDITOR_APPLICATION_SEND_COMMAND,
        EDITOR_APPLICATION_SEND_INPUT, EDITOR_APPLICATION_SEND_POINTER, EDITOR_APPLICATION_SESSION,
        EDITOR_APPLICATION_STEP_FRAME,
    };
    pub use super::assets::api::{
        ASSETS_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS, ASSETS_EDITOR_ASSETS_CREATE_ANIMATION_CLIP,
        ASSETS_EDITOR_ASSETS_CREATE_DATA_ASSET, ASSETS_EDITOR_ASSETS_CREATE_FOLDER,
        ASSETS_EDITOR_ASSETS_CREATE_MATERIAL, ASSETS_EDITOR_ASSETS_CREATE_PRIMITIVE_MESH,
        ASSETS_EDITOR_ASSETS_CREATE_TIMELINE, ASSETS_EDITOR_ASSETS_DELETE, ASSETS_EDITOR_ASSETS_DELETE_FOLDER,
        ASSETS_EDITOR_ASSETS_EDIT_FIELDS, ASSETS_EDITOR_ASSETS_GET_ASSET, ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH,
        ASSETS_EDITOR_ASSETS_GET_ASSETS, ASSETS_EDITOR_ASSETS_GET_DEPENDENCIES, ASSETS_EDITOR_ASSETS_GET_FOLDERS,
        ASSETS_EDITOR_ASSETS_GET_LABELS, ASSETS_EDITOR_ASSETS_GET_PATH, ASSETS_EDITOR_ASSETS_GET_PREVIEW,
        ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION, ASSETS_EDITOR_ASSETS_IMPORT, ASSETS_EDITOR_ASSETS_MOVE,
        ASSETS_EDITOR_ASSETS_READ_BYTES, ASSETS_EDITOR_ASSETS_REFRESH, ASSETS_EDITOR_ASSETS_REIMPORT,
        ASSETS_EDITOR_ASSETS_RENAME, ASSETS_EDITOR_ASSETS_SEARCH, ASSETS_EDITOR_ASSETS_SET_FIELD,
        ASSETS_EDITOR_ASSETS_SET_LABELS, ASSETS_EDITOR_ASSETS_START_ASSET_EDITING,
        ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING, ASSETS_EDITOR_ASSETS_WRITE_BYTES, ASSETS_NODE_ASSETS_SET_NODE_FIELD,
    };
    pub use super::authoring::api::{
        AUTHORING_EDITOR_TOOLS_SET_ACTIVE, VIEWPORTS_VIEWPORT_ACTIVE_TOOL, VIEWPORTS_VIEWPORT_SNAP_SETTINGS,
    };
    pub use super::build::api::{
        BUILD_BUILD_PLAYER, BUILD_BUILD_SCRIPTS, BUILD_CREATE_SCRIPT, SCRIPTING_LOCK_SCRIPT_RELOAD,
        SCRIPTING_RELOAD_SCRIPTS, SCRIPTING_SCRIPT_RELOAD_STATE, SCRIPTING_SET_SCRIPT_CHANGE_POLICY,
        SCRIPTING_UNLOCK_SCRIPT_RELOAD,
    };
    pub use super::diagnostics::api::{
        DIAGNOSTICS_EDITOR_CONSOLE_CLEAR, DIAGNOSTICS_EDITOR_CONSOLE_EXECUTE, DIAGNOSTICS_EDITOR_CONSOLE_GET_COMMANDS,
        DIAGNOSTICS_EDITOR_CONSOLE_GET_ENTRIES, DIAGNOSTICS_EDITOR_CONSOLE_SET_CLEAR_ON_PLAY,
        DIAGNOSTICS_EDITOR_CONSOLE_SET_COLLAPSE_ENABLED, DIAGNOSTICS_EDITOR_CONSOLE_SET_ERROR_PAUSE_ENABLED,
        DIAGNOSTICS_EDITOR_PROFILER_CLEAR, DIAGNOSTICS_EDITOR_PROFILER_CONFIG,
        DIAGNOSTICS_EDITOR_PROFILER_EXPORT_CHROME_TRACE, DIAGNOSTICS_EDITOR_PROFILER_GET_FRAME,
        DIAGNOSTICS_EDITOR_PROFILER_GET_FRAMES, DIAGNOSTICS_EDITOR_PROFILER_GET_SNAPSHOT,
        DIAGNOSTICS_EDITOR_PROFILER_PAUSE, DIAGNOSTICS_EDITOR_PROFILER_RESUME, DIAGNOSTICS_EDITOR_PROFILER_TARGET,
    };
    pub use super::headless::api::{HEADLESS_DESCRIBE_ROUTE, HEADLESS_DESCRIBE_ROUTES, HEADLESS_SNAPSHOT};
    pub use super::inspection::api::{
        INSPECTION_INSPECTOR_ARRAY_EDIT, INSPECTION_INSPECTOR_ATTACH_COMPONENT, INSPECTION_INSPECTOR_ATTACH_SCRIPT,
        INSPECTION_INSPECTOR_DETACH_SCRIPT, INSPECTION_INSPECTOR_GET_ATTACHABLE_COMPONENTS,
        INSPECTION_INSPECTOR_GET_ATTACHABLE_SCRIPTS, INSPECTION_INSPECTOR_GET_COMPONENT_SCHEMAS,
        INSPECTION_INSPECTOR_GET_VALUE, INSPECTION_INSPECTOR_INSPECT, INSPECTION_INSPECTOR_REMOVE_COMPONENT,
        INSPECTION_INSPECTOR_RESET_COMPONENT, INSPECTION_INSPECTOR_REVERT_ALL, INSPECTION_INSPECTOR_REVERT_PROPERTY,
        INSPECTION_INSPECTOR_SET_SECTION_ENABLED, INSPECTION_INSPECTOR_SET_VALUE, SETTINGS_SETTINGS_PAGE_EDIT_FIELDS,
        SETTINGS_SETTINGS_PAGE_GET_REVISION, SETTINGS_SETTINGS_PAGE_VALUE,
    };
    pub use super::jobs::api::{
        SESSION_JOBS_ENQUEUE_IMPORT_ASSET, SESSION_JOBS_LIST, SESSION_JOBS_RUN, SESSION_JOBS_RUN_NEXT,
    };
    pub use super::launcher::api::{
        LAUNCHER_LAUNCHER_CREATE_PROJECT, LAUNCHER_LAUNCHER_OPEN_PROJECT, LAUNCHER_LAUNCHER_RECENT_PROJECTS,
        LAUNCHER_LAUNCHER_REGISTER_EXISTING_PROJECT, LAUNCHER_LAUNCHER_REMOVE_RECENT_PROJECT,
        LAUNCHER_LAUNCHER_SETTINGS, LAUNCHER_LAUNCHER_VALIDATE_PROJECT_PATH,
    };
    pub use super::live::api::{
        AUTHORING_LIGHTING_BAKE_REFLECTIONS, AUTHORING_LIGHTING_BAKE_SCENE, BUILD_BUILD_PIPELINE_BUILD,
        BUILD_BUILD_PIPELINE_CLEAN, DIAGNOSTICS_JOBS_CANCEL, DOCK_SELECT_PANEL, GAME_VIEW_INPUT_STATE, GAME_VIEW_PLAY,
        GAME_VIEW_RENDER_FRAME, GAME_VIEW_SEND_INPUT, GAME_VIEW_SEND_TEXT, LIVE_SELECT_ASSET, LIVE_TIMELINE_SCRUB,
        VIEWPORT_RENDER_FRAME,
    };
    pub use super::managed::api::{
        AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE, AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS,
        AUTHORING_ASSET_ACTION_REGISTRY_REGISTER, AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS,
        AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER, AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES,
        AUTHORING_EDITOR_CREATE_MENU_REGISTER, AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS,
        AUTHORING_EDITOR_TOOLS_REGISTER, BUILD_BUILD_PIPELINE_BUILD_AND_RUN, BUILD_BUILD_PIPELINE_GET_ACTIVE_PROFILE,
        BUILD_BUILD_PIPELINE_GET_PROFILES, BUILD_BUILD_PIPELINE_SET_ACTIVE_PROFILE, EDITOR_EVENTS_SUBSCRIBE,
        EDITOR_EVENTS_UNSUBSCRIBE, REFLECTION_EDITOR_REFLECTION_BUILD_COMPONENT_SCHEMA,
        REFLECTION_EDITOR_REFLECTION_GET_COMPONENT_TYPE_REF, REFLECTION_EDITOR_REFLECTION_GET_INSPECTABLE_MEMBERS,
        REFLECTION_EDITOR_REFLECTION_GET_INSPECTABLE_TYPES, REFLECTION_EDITOR_REFLECTION_REGISTER_SCHEMA_PROVIDER,
        REFLECTION_EDITOR_REFLECTION_UNREGISTER_SCHEMA_PROVIDER,
        VIEWPORTS_EDITOR_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS, VIEWPORTS_EDITOR_OVERLAY_REGISTRY_REGISTER,
        VIEWPORTS_VIEWPORT_BEGIN_GIZMO_DRAG, VIEWPORTS_VIEWPORT_CAMERA, VIEWPORTS_VIEWPORT_CANCEL_GIZMO_DRAG,
        VIEWPORTS_VIEWPORT_CAPTURE, VIEWPORTS_VIEWPORT_END_GIZMO_DRAG, VIEWPORTS_VIEWPORT_FOCUS,
        VIEWPORTS_VIEWPORT_FRAME_SELECTION, VIEWPORTS_VIEWPORT_MODE, VIEWPORTS_VIEWPORT_OPTIONS,
        VIEWPORTS_VIEWPORT_PICK, VIEWPORTS_VIEWPORT_TRANSFORM_SPACE, VIEWPORTS_VIEWPORT_UPDATE_GIZMO_DRAG,
        VIEWPORTS_VIEWPORTS_CLOSE, VIEWPORTS_VIEWPORTS_GET, VIEWPORTS_VIEWPORTS_GET_OPEN_VIEWPORTS,
        VIEWPORTS_VIEWPORTS_OPEN, VIEWPORTS_VIEWPORTS_SET_VIEWPORT_RECT, WINDOWS_DOCKING_GET_LAYOUTS,
        WINDOWS_DOCKING_LOAD_LAYOUT, WINDOWS_DOCKING_MOVE_WINDOW, WINDOWS_DOCKING_RESET_LAYOUT,
        WINDOWS_DOCKING_SAVE_LAYOUT, WINDOWS_EDITOR_COMMANDS_EXECUTE, WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS,
        WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS, WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS,
        WINDOWS_EDITOR_COMMANDS_REGISTER, WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM,
        WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT, WINDOWS_EDITOR_COMMANDS_SEARCH, WINDOWS_EDITOR_WINDOW_CLOSE,
        WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE, WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS,
        WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS, WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER,
        WINDOWS_EDITOR_WINDOW_REPAINT, WINDOWS_EDITOR_WINDOWS_OPEN, WINDOWS_EDITOR_WINDOWS_OPEN_NEW,
        WINDOWS_EDITOR_WINDOWS_TRY_FIND, WORLD_WORLD_NODES_GET_VIEWPORT_STATE, WORLD_WORLD_NODES_SET_VIEWPORT_STATE,
    };
    pub use super::packages::api::{PACKAGES_ENGINE_PACKAGES_GET_PACKAGES, PACKAGES_ENGINE_PACKAGES_SET_ENABLED};
    pub use super::undo::api::{
        UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE, UNDO_EDITOR_UNDO_CAN_REDO, UNDO_EDITOR_UNDO_CAN_UNDO,
        UNDO_EDITOR_UNDO_CLEAR, UNDO_EDITOR_UNDO_END_OPERATION_SCOPE, UNDO_EDITOR_UNDO_EXECUTE,
        UNDO_EDITOR_UNDO_NEXT_REDO_LABEL, UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL, UNDO_EDITOR_UNDO_RECORD,
        UNDO_EDITOR_UNDO_REDO, UNDO_EDITOR_UNDO_UNDO,
    };
    pub use super::world::api::{
        WORLD_NODE_ASSETS_CREATE_NODE_ASSET, WORLD_NODE_ASSETS_INSTANTIATE, WORLD_SELECTION_ACTIVE,
        WORLD_SELECTION_CLEAR, WORLD_SELECTION_NODES, WORLD_SELECTION_SET, WORLD_WORLD_INSPECTOR_SET_COMPONENT_FIELD,
        WORLD_WORLD_INSPECTOR_SET_SCRIPT_FIELD, WORLD_WORLD_NODES_CREATE_NODE, WORLD_WORLD_NODES_DELETE,
        WORLD_WORLD_NODES_DUPLICATE, WORLD_WORLD_NODES_FIND_BY_NAME, WORLD_WORLD_NODES_GET_CHILDREN,
        WORLD_WORLD_NODES_GET_NODE, WORLD_WORLD_NODES_GET_ROOT_NODES, WORLD_WORLD_NODES_GET_TRANSFORM2_D,
        WORLD_WORLD_NODES_GET_TRANSFORM3_D, WORLD_WORLD_NODES_RENAME, WORLD_WORLD_NODES_REORDER,
        WORLD_WORLD_NODES_REPARENT, WORLD_WORLD_NODES_SET_ENABLED, WORLD_WORLD_NODES_SET_TRANSFORM2_D,
        WORLD_WORLD_NODES_SET_TRANSFORM3_D,
    };
    pub use super::world_document::api::{
        WORLD_WORLD_DOCUMENT_CLOSE, WORLD_WORLD_DOCUMENT_CURRENT, WORLD_WORLD_DOCUMENT_IS_DIRTY,
        WORLD_WORLD_DOCUMENT_NAME, WORLD_WORLD_DOCUMENT_NEW, WORLD_WORLD_DOCUMENT_OPEN, WORLD_WORLD_DOCUMENT_PATH,
        WORLD_WORLD_DOCUMENT_ROOTS, WORLD_WORLD_DOCUMENT_SAVE, WORLD_WORLD_DOCUMENT_SAVE_AS,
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
    let (assets_head, assets_rest) = split_before(assets::ROUTES, api::ASSETS_EDITOR_ASSETS_CREATE_ANIMATION_CLIP);
    let (assets_middle, assets_tail) = split_before(assets_rest, api::ASSETS_EDITOR_ASSETS_START_ASSET_EDITING);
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
        (140, jobs::ROUTES),
        (150, live::ROUTES),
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

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::{ConsoleTracingLayer, LogCollector};
use acacia_editor::asset_tree::join_asset_folder;
use acacia_editor::host::EditorHost;
use acacia_editor::project::{self, BuildCancelHandle};
use acacia_editor::protocol;
use acacia_editor::recent::LauncherService;
use acacia_editor::service::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId, EditorJobStatus,
    EditorRefreshHint, EditorService,
};
#[cfg(test)]
use acacia_editor::state::AssetEntry;
use acacia_editor::state::{ComponentArrayOp, ConsoleEntry, DropPosition, SectionKind};
use acacia_node::NodeFile;
use glam::Vec3;
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::dock::bind::DockState;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::thumbnails::ThumbnailCache;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::{ViewportDebugStats, ViewportRenderer};
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::{ViewportDebugStats, ViewportRenderer};
use crate::*;
use acacia_editor_manifest::{build_builtin_manifest, build_builtin_manifest_for_packages};
use acacia_editor_runtime::RuntimePlayBackend;

mod build_actions;
mod build_jobs;
mod command_helpers;
mod console;
mod console_actions;
mod dock_actions;
mod floating_forwarders;
mod game_view;
mod live_control;
mod live_response;
mod live_route;
mod managed_declarations;
mod play_actions;
mod play_runtime;
mod play_session;
mod profiler_actions;
mod project_actions;
mod project_capabilities;
mod project_paths;
mod project_settings;
mod recent_projects;
mod script_build;
mod startup_packages;
mod surface_sync;
mod viewport_input;
mod viewport_preview;
mod viewport_reflect;
mod viewport_surfaces;

use self::build_actions::wire_build_actions;
use self::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};
use self::command_helpers::{
    apply_live_node_edit, asset_id_for_path, merge_command_hints, note_settings_apply_on_next_play,
    parse_labels, reveal_created_asset, run_command,
};
use self::console::{
    log_entry_to_console, push_console_entry_synced, push_console_error, push_console_info,
    push_missing_runtime_data_notice, sync_console,
};
use self::console_actions::wire_console_actions;
use self::dock_actions::{restore_floating_panels, wire_dock};
#[cfg(test)]
use self::game_view::{
    game_view_profile, game_view_profile_labels, panel_point_to_buffer_px, RenderBufferMetrics,
};
use self::game_view::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, seed_game_view_profiles,
    viewport_render_metrics, wire_game_view_actions, ViewportSurfaceMetrics,
};
use self::live_control::control_dispatch_on_ui;
#[cfg(test)]
use self::live_response::encode_png;
#[cfg(test)]
use self::live_route::{parse_live_route, LiveRoute, LiveSurface, PlayAction};
use self::managed_declarations::{
    load_managed_editor_declarations, managed_menu_entries, managed_window_panels,
    node_create_menu_entries,
};
use self::play_actions::wire_play_actions;
use self::play_runtime::{enter_play, step_play_world, LivePlayFrame};
#[cfg(test)]
use self::play_session::play_can_step_one_state;
use self::play_session::{
    play_should_step_state, viewport_should_consume_play_snapshot, PlaySessionState,
};
use self::profiler_actions::wire_profiler_actions;
use self::project_actions::wire_project_actions;
#[cfg(test)]
use self::project_capabilities::{
    build_target_for_project, editor_package_capabilities_for_project,
    enabled_build_targets_for_project, host_target_index, host_target_token,
    render_authoring_capabilities_for_project, sync_build_targets_for_project,
    EditorPackageCapabilities,
};
use self::project_capabilities::{
    panel_availability_for_project, sync_package_capabilities_for_project,
};
use self::project_paths::{
    loaded_project_root, node_asset_stem, project_relative_path, selected_asset_paths,
    unique_asset_stem, unique_folder_name,
};
#[cfg(test)]
use self::project_paths::{
    project_path_matches_current, save_world_as_filename_seed, world_open_argument,
};
use self::project_settings::project_settings_categories;
use self::recent_projects::refresh_recent_project_rows;
use self::script_build::apply_script_build_result_with_live_reload;
#[cfg(test)]
use self::startup_packages::missing_editor_packages_for_project;
use self::startup_packages::validate_startup_editor_package_support;
use self::surface_sync::{
    set_is_building_surfaces, set_text_input_focused_surfaces, sync_all_surfaces,
    sync_game_view_camera_status_surfaces, sync_hierarchies_surfaces, sync_hints_surfaces,
    sync_inspector_surfaces, sync_profiler_surfaces,
};
#[cfg(test)]
use self::viewport_input::{play_key_name, play_text_input};
use self::viewport_input::{wire_viewport_input, ViewportInput};
#[cfg(test)]
use self::viewport_preview::ui_document_preview_world;
use self::viewport_preview::{
    is_ui_document_preview_asset, sync_asset_preview, sync_authoring_viewport_preview,
    ViewportPreviewKey,
};
use self::viewport_reflect::{end_timeline_scrub, preview_timeline_at, reflect_world_to_viewport};
use self::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces, is_known_viewport_context_kind,
    set_viewport_context_kind_surfaces, sync_asset_preview_frame_surfaces,
    sync_game_view_frame_surfaces, sync_viewport_context_from_dock, sync_viewport_frame_surfaces,
    sync_viewport_view_mode, viewport_size_from_surfaces,
};

thread_local! {
    /// Shell-side thumbnail cache for the asset browser. Lives on the UI thread
    /// (it holds non-`Send` `slint::Image`s) and is consulted by the panel sink
    /// layer while building the asset grid; threading it explicitly through every
    /// action closure would be noise, so the single-threaded shell reaches it
    /// here at each sync seam.
    static THUMBS: ThumbnailCache = ThumbnailCache::default();
}

thread_local! {
    /// Handles the inspector->viewport reflect loop reaches at the `run_command`
    /// seam: after an edit produces an `EditorRefreshHint::World`, the edited
    /// world is re-serialized and reloaded into the live renderer so the viewport
    /// reflects the change. Set once at startup; like THUMBS, threading the
    /// renderer through every action closure would be noise on the single-threaded
    /// shell. `playing` suppresses authoring reflect while Game View owns runtime
    /// output.
    static REFLECT: RefCell<Option<ReflectHandles>> = RefCell::new(None);
}

/// Shared handles the reflect loop borrows on the UI thread. Stored behind
/// `REFLECT` so `run_command` can reach the live renderer without threading it
/// through ~30 action closures.
struct ReflectHandles {
    renderer: Rc<RefCell<ViewportRenderer>>,
    play_renderer: Rc<RefCell<ViewportRenderer>>,
    playing: Rc<RefCell<bool>>,
    /// True while a timeline scrub owns the viewport (see `scrubbing` in `run`).
    /// `reflect_world_to_viewport` reads it to skip clobbering the previewed pose;
    /// `preview_timeline_at` / the scrub-end handler set and clear it.
    scrubbing: Rc<RefCell<bool>>,
    viewport_frame_requests: Rc<RefCell<u8>>,
    asset_preview_frame_requests: Rc<RefCell<u8>>,
    game_view_frame_requests: Rc<RefCell<u8>>,
    active_viewport_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>>,
    active_asset_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>>,
}

thread_local! {
    /// Live-control handles the socket pump reaches on the UI thread. Set once at
    /// startup when `ACACIA_EDITOR_SHELL_SERVE` enables the control server; the
    /// `Send` closure posted from the transport thread reads them here so the
    /// `!Send` `Rc`s never cross a thread boundary (mirrors THUMBS / REFLECT).
    static LIVE: RefCell<Option<LiveHandles>> = RefCell::new(None);
}

/// Handles the live-control pump borrows on the UI thread to drive the running
/// editor in response to wire requests: the host for edits, and the renderer /
/// play state for the live-only `render_frame` and `play` routes.
struct LiveHandles {
    host: Rc<RefCell<EditorHost>>,
    renderer: Rc<RefCell<ViewportRenderer>>,
    play_renderer: Rc<RefCell<ViewportRenderer>>,
    dock: Rc<RefCell<DockState>>,
    play_state: Rc<RefCell<PlaySessionState>>,
    playing: Rc<RefCell<bool>>,
    paused: Rc<RefCell<bool>>,
    play_backend: Rc<RefCell<RuntimePlayBackend>>,
    viewport_frame_requests: Rc<RefCell<u8>>,
    game_view_frame_requests: Rc<RefCell<u8>>,
    project_root: Rc<PathBuf>,
    active_build: Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
}

/// Initial dock-area size used to seed the first solve before the window is
/// shown. The dock area's `changed` callbacks correct it to the real size on the
/// first layout pass. Derived from the window minimum minus the menu strip.
const INITIAL_DOCK_W: f32 = 1100.0;
const INITIAL_DOCK_H: f32 = 690.0;

/// Initial offscreen render size before Slint reports the real docked panel
/// rect. After startup, each viewport owns a physical-pixel render target that
/// tracks its visible content rect.
const VIEWPORT_WIDTH: u32 = 1280;
const VIEWPORT_HEIGHT: u32 = 720;
const MAX_VIEWPORT_DEVICE_SIZE: u32 = 4096;
const EDITOR_VIEWPORT_FRAME_INTERVAL_MS: u64 = 33;
const VIEWPORT_SINGLE_FRAME_REQUEST: u8 = 1;
const VIEWPORT_SETTLE_FRAME_REQUESTS: u8 = 8;
const UI_PREVIEW_REFERENCE_WIDTH: u32 = 960;
const UI_PREVIEW_REFERENCE_HEIGHT: u32 = 448;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum UiDocumentPreviewMode {
    #[default]
    Document,
    Overlay,
    Camera2D,
    World2D,
}

impl UiDocumentPreviewMode {
    fn from_bridge_value(value: i32) -> Self {
        match value {
            1 => Self::Overlay,
            2 => Self::Camera2D,
            3 => Self::World2D,
            _ => Self::Document,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Overlay => "overlay",
            Self::Camera2D => "camera2d",
            Self::World2D => "world2d",
        }
    }

    fn render_mode(self) -> &'static str {
        match self {
            Self::Document | Self::Overlay => "ScreenSpaceOverlay",
            Self::Camera2D => "ScreenSpaceCamera",
            Self::World2D => "WorldSpace",
        }
    }
}

/// Shell-local profiler panel state (UI-thread only). `selected` pins the detail
/// view to a frame number; when `follow_live` is set the panel follows the latest
/// frame instead. `enabled` mirrors the collection toggle. These are not editor
/// commands — profiler data is live engine telemetry, like the viewport image.
struct ProfilerUiState {
    selected: Option<u64>,
    follow_live: bool,
    enabled: bool,
}

fn request_viewport_frames(requests: &Rc<RefCell<u8>>, frames: u8) {
    let mut pending = requests.borrow_mut();
    *pending = (*pending).max(frames);
}

fn editor_surface_should_render(
    drive_continuously: bool,
    visible: bool,
    requested_frames: u8,
    size_changed: bool,
    live_frame_available: bool,
) -> bool {
    drive_continuously
        || (visible && (requested_frames > 0 || size_changed || live_frame_available))
}

fn editor_surface_can_poll_pending_readback(
    drive_continuously: bool,
    live_frame_available: bool,
) -> bool {
    !drive_continuously && !live_frame_available
}

impl Default for ProfilerUiState {
    fn default() -> Self {
        Self {
            selected: None,
            follow_live: true,
            enabled: true,
        }
    }
}

fn smoke_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::Other,
        format!("acacia-editor-shell smoke: {}", message.into()),
    )
}

fn smoke_assert_dock_float_round_trip(
    dock: &mut DockState,
    window: &MainWindow,
) -> Result<(), std::io::Error> {
    let bridge = window.global::<EditorBridge>();
    let default_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    if !dock.float_panel(dock::registry::INSPECTOR) {
        return Err(smoke_error(
            "Inspector panel should float from the default dock",
        ));
    }
    dock.push_models(window);
    let floated_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    let floated_menu_open = bridge
        .get_window_menu()
        .iter()
        .any(|entry| entry.id.as_str() == dock::registry::INSPECTOR && entry.open);
    if !dock.is_floating(dock::registry::INSPECTOR) || !floated_menu_open {
        return Err(smoke_error(
            "floating Inspector should remain open in the Window menu",
        ));
    }

    if !dock.dock_floating_panel(dock::registry::INSPECTOR) {
        return Err(smoke_error(
            "floating Inspector should dock back into the tree",
        ));
    }
    dock.push_models(window);
    let redocked_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    let redocked_menu_open = bridge
        .get_window_menu()
        .iter()
        .any(|entry| entry.id.as_str() == dock::registry::INSPECTOR && entry.open);
    if dock.is_floating(dock::registry::INSPECTOR) || !redocked_menu_open {
        return Err(smoke_error(
            "redocked Inspector should not remain floating and should stay open",
        ));
    }
    if redocked_leaves != default_leaves {
        return Err(smoke_error(
            "redocked Inspector should restore its right-side dock leaf",
        ));
    }

    println!(
        "acacia-editor-shell smoke: dock_float panel=inspector default_leaves={default_leaves} \
         floated_leaves={floated_leaves} redocked_leaves={redocked_leaves}",
    );
    Ok(())
}

fn smoke_assert_inspector_paths(
    host: &Rc<RefCell<EditorHost>>,
    window: &MainWindow,
) -> Result<(), std::io::Error> {
    let (node_id, node_name, project_name, requires_script_node) = {
        let snapshot = host.borrow().service().snapshot();
        let requires_script_node = snapshot.project_name == "acacia-browser-quest";
        let scripted = snapshot.nodes.iter().find(|node| !node.scripts.is_empty());
        if requires_script_node && scripted.is_none() {
            return Err(smoke_error(
                "Browser Quest should expose at least one scripted world node",
            ));
        }
        let node = scripted
            .or_else(|| snapshot.nodes.iter().find(|node| node.name != "Root"))
            .or_else(|| snapshot.nodes.first())
            .ok_or_else(|| smoke_error("world node hierarchy should not be empty"))?;
        (
            node.id.clone(),
            node.name.clone(),
            snapshot.project_name,
            requires_script_node,
        )
    };

    let result = run_command(host, window, {
        let node_id = node_id.clone();
        move |service| service.select_node(&node_id)
    });
    if !result.is_success() {
        return Err(smoke_error(format!(
            "node selection failed for {node_name}: {}",
            result.message
        )));
    }

    let node_snapshot = host.borrow().service().snapshot();
    let bridge = window.global::<EditorBridge>();
    let node_bridge_rows = slint::Model::row_count(&bridge.get_inspector_rows());
    let node_field_rows: usize = node_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();
    let script_sections = node_snapshot
        .inspector_sections
        .iter()
        .filter(|section| section.kind == SectionKind::Script)
        .count();
    let script_rows = node_snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| section.fields.iter())
        .filter(|field| field.is_script)
        .count();

    if node_snapshot.selected_node_id != node_id {
        return Err(smoke_error(
            "node selection did not reach the service snapshot",
        ));
    }
    if !node_snapshot.selected_asset_id.is_empty() {
        return Err(smoke_error(
            "node selection should clear the selected asset",
        ));
    }
    if node_snapshot.inspector_sections.is_empty() || node_bridge_rows == 0 {
        return Err(smoke_error("node selection should populate Inspector rows"));
    }
    if bridge.get_inspector_target_name().as_str() != node_name {
        return Err(smoke_error(
            "Inspector target name did not match selected node",
        ));
    }
    if bridge.get_inspector_target_source().as_str() != "World Node" {
        return Err(smoke_error(
            "Inspector target source did not identify a world node",
        ));
    }
    if bridge.get_inspector_target_type().as_str() != "node" {
        return Err(smoke_error(
            "Inspector target type did not identify a world node",
        ));
    }
    if bridge.get_selected_node_id().as_str() != node_id
        || bridge.get_inspector_selection_count() != node_snapshot.selected_node_ids.len() as i32
    {
        return Err(smoke_error(
            "node selection metadata did not reach the Inspector bridge",
        ));
    }
    if !bridge.get_has_inspector_selection()
        || !bridge.get_inspector_can_rename()
        || !bridge.get_inspector_has_enabled_toggle()
    {
        return Err(smoke_error(
            "node Inspector target affordances should be enabled",
        ));
    }
    if requires_script_node && (script_sections == 0 || script_rows == 0) {
        return Err(smoke_error(
            "Browser Quest scripted node should expose script Inspector rows",
        ));
    }

    let (asset_id, asset_name, asset_kind) = {
        let snapshot = host.borrow().service().snapshot();
        let asset = snapshot
            .assets
            .iter()
            .find(|asset| !asset.inspector_fields.is_empty())
            .ok_or_else(|| smoke_error("asset browser should expose inspectable assets"))?;
        (asset.id.clone(), asset.name.clone(), asset.kind.clone())
    };

    let result = run_command(host, window, {
        let asset_id = asset_id.clone();
        move |service| service.select_asset(&asset_id)
    });
    if !result.is_success() {
        return Err(smoke_error(format!(
            "asset selection failed for {asset_name}: {}",
            result.message
        )));
    }

    let asset_snapshot = host.borrow().service().snapshot();
    let asset_bridge_rows = slint::Model::row_count(&bridge.get_inspector_rows());
    let asset_field_rows: usize = asset_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();

    if asset_snapshot.selected_asset_id != asset_id {
        return Err(smoke_error(
            "asset selection did not reach the service snapshot",
        ));
    }
    if !asset_snapshot.selected_node_id.is_empty() {
        return Err(smoke_error(
            "asset selection should clear the selected node",
        ));
    }
    if asset_snapshot.inspector_sections.is_empty() || asset_bridge_rows == 0 {
        return Err(smoke_error(
            "asset selection should populate Inspector rows",
        ));
    }
    if bridge.get_inspector_target_name().as_str() != asset_name
        || bridge.get_inspector_target_kind().as_str() != asset_kind
    {
        return Err(smoke_error("Inspector target did not match selected asset"));
    }
    if bridge.get_inspector_target_source().as_str() != "Asset"
        || bridge.get_selected_asset_name().as_str() != asset_name
        || bridge.get_selected_asset_kind().as_str() != asset_kind
        || bridge.get_selected_asset_path().is_empty()
        || bridge.get_selected_asset_state().is_empty()
    {
        return Err(smoke_error(
            "asset selection metadata did not reach the bridge",
        ));
    }
    if bridge.get_inspector_target_type().as_str() != "asset" {
        return Err(smoke_error(
            "Inspector target type did not identify an asset",
        ));
    }
    if !bridge.get_has_inspector_selection()
        || bridge.get_inspector_can_rename()
        || bridge.get_inspector_has_enabled_toggle()
    {
        return Err(smoke_error(
            "asset Inspector target affordances should be read-only",
        ));
    }

    // Project-settings probe: the Window-menu action switches the inspector to
    // the project-settings target, populated from the injected provider
    // categories (Player/Layers/Physics/Physics 2D/Audio Mixer/Input/
    // Navigation). The selection clears the prior node/asset target and surfaces
    // the fixed "Project Settings" header.
    let result = run_command(host, window, move |service| {
        service.select_project_settings()
    });
    if !result.is_success() {
        return Err(smoke_error(format!(
            "project-settings selection failed: {}",
            result.message
        )));
    }

    let settings_snapshot = host.borrow().service().snapshot();
    let settings_bridge_rows = slint::Model::row_count(&bridge.get_inspector_rows());
    let settings_field_rows: usize = settings_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();

    if settings_snapshot.inspector_target_type != "project-settings" {
        return Err(smoke_error(
            "project-settings selection did not reach the service snapshot",
        ));
    }
    if !settings_snapshot.selected_node_id.is_empty()
        || !settings_snapshot.selected_asset_id.is_empty()
    {
        return Err(smoke_error(
            "project-settings selection should clear the node/asset target",
        ));
    }
    if settings_snapshot.inspector_sections.is_empty() || settings_bridge_rows == 0 {
        return Err(smoke_error(
            "project-settings selection should populate Inspector rows",
        ));
    }
    if bridge.get_inspector_target_type().as_str() != "project-settings" {
        return Err(smoke_error(
            "Inspector target type did not identify project settings",
        ));
    }
    if bridge.get_inspector_target_name().as_str() != "Project Settings" {
        return Err(smoke_error(
            "Inspector target name did not identify project settings",
        ));
    }
    if !bridge.get_has_inspector_selection()
        || bridge.get_inspector_can_rename()
        || bridge.get_inspector_has_enabled_toggle()
    {
        return Err(smoke_error(
            "project-settings Inspector target affordances should be read-only",
        ));
    }

    println!(
        "acacia-editor-shell smoke: inspector project=\"{project_name}\" node=\"{node_name}\" \
         node_sections={node_sections} node_fields={node_field_rows} node_bridge_rows={node_bridge_rows} \
         script_sections={script_sections} script_rows={script_rows} asset=\"{asset_name}\" \
         asset_kind=\"{asset_kind}\" asset_sections={asset_sections} asset_fields={asset_field_rows} \
         asset_bridge_rows={asset_bridge_rows} settings_sections={settings_sections} \
         settings_fields={settings_field_rows} settings_bridge_rows={settings_bridge_rows}",
        node_sections = node_snapshot.inspector_sections.len(),
        asset_sections = asset_snapshot.inspector_sections.len(),
        settings_sections = settings_snapshot.inspector_sections.len(),
    );
    Ok(())
}

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Route engine `tracing` events into a channel the editor drains into the
    // console panel. `try_init` (not `init`) so a test harness or a second call
    // can't panic on an already-installed global subscriber.
    let (log_tx, log_rx) = LogCollector::channel();
    let _ = tracing_subscriber::registry()
        .with(ConsoleTracingLayer::new(log_tx))
        .try_init();

    // Build the editor host from the configured startup project so the panels
    // show real project data. The host lives behind a shared handle so every
    // action callback can borrow it on the UI thread.
    let startup_project_root = startup_project_path();
    validate_startup_editor_package_support(&startup_project_root).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("editor package check failed: {err}"),
        )
    })?;
    let smoke_mode =
        std::env::var_os("ACACIA_EDITOR_SHELL_SMOKE").is_some_and(|value| value == "1");
    let host = Rc::new(RefCell::new(build_startup_host(
        &startup_project_root,
        smoke_mode,
    )?));
    let managed_editor = Rc::new(load_managed_editor_declarations().map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("managed editor startup failed: {err}"),
        )
    })?);
    let snapshot = host.borrow().service().snapshot();

    // Project root for the native file dialog. Asset paths are project-relative,
    // so import/move closures rebase the dialog's absolute pick against this.
    let project_root = Rc::new(startup_project_root);

    // Recent-projects launcher backing the File menu's Open Project / Recent
    // Projects section. Persists to `~/Library/Application Support/acacia/
    // editor-recents.toml`; the startup project is registered into the list so
    // the editor it was launched from is itself a recent. Shared into the action
    // closures via an `Rc`.
    let launcher = Rc::new(LauncherService::new());
    if let Err(err) = launcher.register_existing_project(project_root.as_path()) {
        // A recents failure must never abort startup -- the editor opens fine
        // without a populated Recent Projects list.
        eprintln!("acacia-editor-shell: could not register startup project in recents: {err}");
    }

    let window = MainWindow::new()?;
    window.window().set_maximized(true);
    {
        let bridge = window.global::<EditorBridge>();
        let manifest = host
            .borrow()
            .service()
            .component_manifest()
            .cloned()
            .unwrap_or_else(build_builtin_manifest);
        bridge.set_node_create_menu_entries(node_create_menu_entries(&managed_editor, &manifest));
        bridge.set_managed_menu_items(managed_menu_entries(&managed_editor));
        sync_package_capabilities_for_project(&bridge, project_root.as_path());
    }
    sync_all_surfaces(&window, &snapshot);

    if smoke_mode {
        // Smoke mode: prove the snapshot-to-panel wiring and the engine render
        // path end-to-end without opening a window.
        println!(
            "acacia-editor-shell smoke: project=\"{project}\" hierarchy_rows={hierarchy} \
             assets={assets} console={console} inspector_rows={inspector}",
            project = snapshot.project_name,
            hierarchy = snapshot.nodes.len(),
            assets = snapshot.assets.len(),
            console = snapshot.console_entries.len(),
            inspector = snapshot.inspector_fields.len(),
        );

        // Asset-browser wiring: folder tree size and, across the browsable
        // (top-level) assets, how many resolve to a real decoded image thumbnail
        // versus a per-kind placeholder.
        let folder_tree = acacia_editor::asset_tree::folder_tree(&snapshot.assets);
        let folders = folder_tree.len();
        let browsable = acacia_editor::asset_tree::assets_in_folder(&snapshot.assets, "", true);
        let thumbs_image = browsable
            .iter()
            .filter(|asset| thumbnails::is_image_path(&asset.path))
            .count();
        let thumbs_placeholder = browsable.len() - thumbs_image;
        println!(
            "acacia-editor-shell smoke: folders={folders} thumbs_image={thumbs_image} \
             thumbs_placeholder={thumbs_placeholder}",
        );

        // Exercise the dock wiring against a real window: solve the default tree
        // and confirm it pushes the expected leaf/splitter models into the
        // bridge global (4 leaves: hierarchy, viewport, assets+console, inspector;
        // 3 gutters: 2 in the root row + 1 in the center column).
        let mut dock = DockState::new();
        dock.set_managed_panels(managed_window_panels(&managed_editor));
        dock.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
        dock.push_models(&window);
        let bridge = window.global::<EditorBridge>();
        let leaves = slint::Model::row_count(&bridge.get_dock_leaves());
        let splitters = slint::Model::row_count(&bridge.get_dock_splitters());
        let window_menu = slint::Model::row_count(&bridge.get_window_menu());
        println!(
            "acacia-editor-shell smoke: dock leaves={leaves} splitters={splitters} \
             window_menu={window_menu} viewport_mounted={mounted}",
            mounted = dock.is_viewport_mounted(),
        );
        smoke_assert_dock_float_round_trip(&mut dock, &window)?;
        smoke_assert_inspector_paths(&host, &window)?;

        let mut renderer = ViewportRenderer::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
        renderer.set_mesh_cache_dir(project_root.join(".acacia-cache/imports/desktop"));
        renderer.set_project_root(project_root.as_ref().to_path_buf());
        configure_viewport_project_assets(&mut renderer, project_root.as_ref()).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("acacia-editor-shell smoke: {err}"),
            )
        })?;
        let Some(world) = load_initial_world(&host).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("acacia-editor-shell smoke: {err}"),
            )
        })?
        else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "acacia-editor-shell smoke: no startup world could be loaded",
            )
            .into());
        };
        renderer.set_world(&world).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("acacia-editor-shell smoke: set_world failed: {err}"),
            )
        })?;
        let mut bytes = Vec::new();
        for _ in 0..240 {
            bytes = renderer.render();
            if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
                bytes = frame;
            }
            let stats = renderer.debug_stats();
            if summarize(&bytes).0 && viewport_content_ready(&stats) {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let render_stats = renderer.debug_stats();
        let (w, h) = (renderer.width(), renderer.height());
        let center = center_pixel(&bytes, w, h);
        let (non_blank, mean_luma) = summarize(&bytes);
        println!(
            "acacia-editor-shell smoke: viewport {w}x{h} gpu_ready={gpu} center_rgba={center:?} \
             non_blank={non_blank} mean_luma={mean_luma:.4}",
            gpu = renderer.gpu_ready(),
        );
        renderer.resize(960, 540);
        let mut resized_bytes = bytes.clone();
        for _ in 0..120 {
            resized_bytes = renderer.render();
            if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
                resized_bytes = frame;
            }
            if summarize(&resized_bytes).0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let resized_stats = renderer.debug_stats();
        let resized_center = center_pixel(&resized_bytes, renderer.width(), renderer.height());
        let (resize_non_blank, resize_mean_luma) = summarize(&resized_bytes);
        println!(
            "acacia-editor-shell smoke: resize viewport {w}x{h} center_rgba={center:?} \
             non_blank={non_blank} mean_luma={mean_luma:.4} readbacks={readbacks}",
            w = renderer.width(),
            h = renderer.height(),
            center = resized_center,
            non_blank = resize_non_blank,
            mean_luma = resize_mean_luma,
            readbacks = resized_stats.completed_readbacks,
        );
        let viewport_smoke_failed = renderer.gpu_ready() && (!non_blank || !resize_non_blank);
        println!(
            "acacia-editor-shell smoke: world2d cameras={cameras} g2d={g2d} \
             sprites={sprites} sprite_catalog={sprite_catalog} sprite_loaded={sprite_loaded} \
             collected_sprites={collected_sprites} prepared_sprites={prepared_sprites} \
             prepared_atlases={prepared_atlases} placeholder_atlases={placeholder_atlases} \
             viewable_atlases={viewable_atlases} alpha_max={alpha_max} \
             first_sprite=({first_sprite_x:.2},{first_sprite_y:.2}) tilemaps={tilemaps} \
             tile_catalog={tile_catalog} tile_loaded={tile_loaded} prepared_tilemaps={prepared_tilemaps} \
             tile_cells={tile_cells} nonzero_tiles={nonzero_tiles} tile_atlases={tile_atlases} \
             tile_viewable={tile_viewable} \
             asset_refs=s:{asset_ref_sprites}/a:{asset_ref_anim_clips}/ts:{asset_ref_tilesets}/td:{asset_ref_tile_data} \
             asset_state=loading:{asset_loading}/failed:{asset_failed}/missing:{asset_missing} \
             sprite_gpu={sprite_gpu} sprite_view={sprite_view} sprite_frame={sprite_frame} \
             sprite_instances={sprite_instances} tile_gpu={tile_gpu} fullscreen={fullscreen} \
             readback_pending={readback_pending} readbacks={readbacks}",
            cameras = render_stats.cameras_2d,
            g2d = render_stats.global_transforms_2d,
            sprites = render_stats.sprite_renderers,
            sprite_catalog = render_stats.sprite_catalog_hits,
            sprite_loaded = render_stats.sprite_loaded,
            collected_sprites = render_stats.collected_sprites,
            prepared_sprites = render_stats.prepared_sprites,
            prepared_atlases = render_stats.prepared_atlases,
            placeholder_atlases = render_stats.prepared_placeholder_atlases,
            viewable_atlases = render_stats.prepared_viewable_atlases,
            alpha_max = render_stats.prepared_alpha_max,
            first_sprite_x = render_stats.first_sprite_x,
            first_sprite_y = render_stats.first_sprite_y,
            tilemaps = render_stats.tilemaps,
            tile_catalog = render_stats.tile_catalog_hits,
            tile_loaded = render_stats.tile_loaded,
            prepared_tilemaps = render_stats.prepared_tilemaps,
            tile_cells = render_stats.prepared_tile_cells,
            nonzero_tiles = render_stats.prepared_nonzero_tiles,
            tile_atlases = render_stats.prepared_tile_atlases,
            tile_viewable = render_stats.prepared_tile_viewable_atlases,
            asset_ref_sprites = render_stats.asset_preload_sprites,
            asset_ref_anim_clips = render_stats.asset_preload_anim_clips,
            asset_ref_tilesets = render_stats.asset_preload_tilesets,
            asset_ref_tile_data = render_stats.asset_preload_tile_data,
            asset_loading = render_stats.asset_loading,
            asset_failed = render_stats.asset_failed,
            asset_missing = render_stats.asset_missing,
            sprite_gpu = render_stats.sprite_render_resources,
            sprite_view = render_stats.sprite_view_buffer,
            sprite_frame = render_stats.sprite_prepared_frame,
            sprite_instances = render_stats.sprite_instance_buffer,
            tile_gpu = render_stats.tilemap_render_resources,
            fullscreen = render_stats.fullscreen_pipeline,
            readback_pending = render_stats.readback_pending,
            readbacks = render_stats.completed_readbacks,
        );
        // Drive a few more frames so the profiler ring buffer fills (the finalize
        // system records frame N during frame N+1's EarlyUpdate), then prove the
        // profiler snapshot transport and the sync_profiler builders end-to-end.
        for _ in 0..5 {
            renderer.render();
        }
        let snap = renderer.profiler_snapshot(None);
        let (phase_count, system_count, span_count, gpu_pass_count) = snap
            .selected_detail
            .as_ref()
            .map(|detail| {
                (
                    detail.phases.iter().count(),
                    detail.systems.len(),
                    detail.spans.len(),
                    detail.gpu_passes.len(),
                )
            })
            .unwrap_or((0, 0, 0, 0));
        println!(
            "acacia-editor-shell smoke: profiler frames={frames} phases={phase_count} \
             systems={system_count} spans={span_count} gpu_passes={gpu_pass_count}",
            frames = snap.summaries.len(),
        );
        if let Some(detail) = snap.selected_detail.as_ref() {
            let names = detail
                .gpu_passes
                .iter()
                .map(|pass| pass.name.as_str())
                .collect::<Vec<_>>()
                .join(",");
            println!("acacia-editor-shell smoke: gpu_pass_names={names}");
        }
        assert!(
            !snap.summaries.is_empty(),
            "profiler should have recorded at least one frame after several updates"
        );
        assert!(
            snap.selected_detail.is_some(),
            "profiler snapshot should expose a selected/latest frame detail"
        );
        assert_eq!(
            phase_count, 7,
            "frame detail should carry all 7 scheduler phases, got {phase_count}"
        );
        assert!(
            span_count >= 1,
            "editor render loop should record at least the engine_update span, got {span_count}"
        );
        assert!(
            !viewport_smoke_failed,
            "viewport and resized viewport should both render nonblank frames"
        );
        return Ok(());
    }

    // The live engine renderer and profiler UI state are shared handles so both
    // the action callbacks and the per-frame timer can borrow them on the UI
    // thread (mirrors the host handle). The renderer drives the viewport image and
    // is the source of the profiler panel's live telemetry.
    let renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    let asset_preview_renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    let play_renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    // Point the viewport at the project's mesh import cache so worlds render real
    // imported geometry. Missing meshes remain missing rather than being replaced
    // with editor stand-ins.
    {
        let mut r = renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "viewport");
            }
        }
    }
    {
        let mut r = play_renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "game view");
            }
        }
    }
    {
        let mut r = asset_preview_renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "asset preview");
            }
        }
    }
    match load_initial_world(&host) {
        Ok(Some(world)) => {
            let loaded_viewport_mode = {
                let mut renderer = renderer.borrow_mut();
                match renderer.set_world(&world) {
                    Ok(()) => Some(renderer.view_mode()),
                    Err(err) => {
                        push_console_error(
                            &window,
                            &host,
                            format!("viewport world load failed: {err}"),
                            "viewport",
                        );
                        None
                    }
                }
            };
            if let Some(mode) = loaded_viewport_mode {
                sync_viewport_view_mode(&window, mode);
            }
            if let Err(err) = play_renderer.borrow_mut().reload_runtime_world(&world) {
                push_console_error(
                    &window,
                    &host,
                    format!("game view world load failed: {err}"),
                    "game view",
                );
            }
        }
        Ok(None) => {}
        Err(err) => {
            push_console_error(
                &window,
                &host,
                format!("viewport world load failed: {err}"),
                "viewport",
            );
        }
    }
    let profiler_ui = Rc::new(RefCell::new(ProfilerUiState::default()));

    // Shared play-mode flag: false in edit mode. Play mode flips it; the reflect
    // loop and the render timer both read it. The play backend owns its own
    // headless runtime world (separate from the viewport's preview world).
    let playing = Rc::new(RefCell::new(false));
    // Shared scrub flag: true only while the user drags the timeline playhead (the
    // edit-time scrub preview, M4). It suppresses the two paths that would re-load
    // the authoring scene over the previewed pose -- `reflect_world_to_viewport`
    // and the Game View's edit-mode authored reload -- so the sampled transforms
    // stay on screen until the scrub ends. Cleared on pointer-up, which then
    // re-reflects the untouched authoring scene.
    let scrubbing = Rc::new(RefCell::new(false));
    // Shared pause flag: only meaningful while `playing`. The render timer reads it
    // and skips `backend.step(1)` while paused (the backend has no pause concept --
    // not stepping IS pausing). The Step button advances exactly one frame. Reset
    // to false whenever play mode is entered, exited, or the session dies.
    let paused = Rc::new(RefCell::new(false));
    let play_state = Rc::new(RefCell::new(PlaySessionState::Stopped));
    let play_backend = Rc::new(RefCell::new(RuntimePlayBackend::new()));
    let viewport_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let asset_preview_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let game_view_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let active_viewport_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>> =
        Rc::new(RefCell::new(None));
    let active_asset_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>> =
        Rc::new(RefCell::new(None));

    // Register the reflect handles so `run_command` can push edited worlds into
    // the live viewport (the inspector->viewport reflect loop).
    REFLECT.with(|cell| {
        *cell.borrow_mut() = Some(ReflectHandles {
            renderer: Rc::clone(&renderer),
            play_renderer: Rc::clone(&play_renderer),
            playing: Rc::clone(&playing),
            scrubbing: Rc::clone(&scrubbing),
            viewport_frame_requests: Rc::clone(&viewport_frame_requests),
            asset_preview_frame_requests: Rc::clone(&asset_preview_frame_requests),
            game_view_frame_requests: Rc::clone(&game_view_frame_requests),
            active_viewport_preview_key: Rc::clone(&active_viewport_preview_key),
            active_asset_preview_key: Rc::clone(&active_asset_preview_key),
        });
    });

    // Build-scripts completion channel: the on_build_scripts handler spawns a
    // thread that sends its result here; the viewport timer drains the receiver
    // each tick and applies the outcome on the UI thread (see the timer closure).
    let (build_tx, build_rx) = std::sync::mpsc::channel::<BuildScriptsCompletion>();

    // Platform-build (File > Build...) streaming channel: the on_start_build handler
    // spawns a thread that sends each output line + the terminal result here; the
    // viewport timer drains it each tick, appending lines to the Console and
    // resolving the Tasks job on the UI thread (see the timer closure).
    let (platform_build_tx, platform_build_rx) = std::sync::mpsc::channel::<PlatformBuildMessage>();

    // The currently-running build (Build Scripts OR a platform Build) and its
    // cancel handle, or `None` when no build is in flight. This single slot is
    // the source of truth for the one-build-at-a-time invariant: both start
    // handlers reject when it is occupied, the cancel handler reads it to kill
    // the live child, the shutdown sweep kills it on exit, and the timer drain
    // clears it once the build settles.
    let active_build: Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>> =
        Rc::new(RefCell::new(None));
    let pending_play_after_build: Rc<RefCell<Option<EditorJobId>>> = Rc::new(RefCell::new(None));

    // Dock layout state, kept in its own cell so a dock mutation never needs the
    // host borrow. Seed an initial solve so the first frame has positioned
    // panels; the dock area's `changed` callbacks correct it to the real size on
    // the first layout pass.
    let dock = Rc::new(RefCell::new(DockState::new()));
    {
        let mut dock_state = dock.borrow_mut();
        dock_state.set_panel_availability(panel_availability_for_project(project_root.as_ref()));
        dock_state.set_managed_panels(managed_window_panels(&managed_editor));
    }

    // Seed the Build window from the open project's enabled platform packages.
    // `acacia-platform-build` alone contributes the window but no concrete
    // targets; concrete platform packages contribute the dropdown entries.
    {
        let bridge = window.global::<EditorBridge>();
        sync_package_capabilities_for_project(&bridge, project_root.as_ref());
        bridge.set_game_view_profile_index(1);
        seed_game_view_profiles(&bridge);
    }

    wire_actions(
        &window,
        &host,
        &project_root,
        &launcher,
        &renderer,
        &play_renderer,
        &dock,
        &profiler_ui,
        &play_backend,
        &play_state,
        &playing,
        &paused,
        &managed_editor,
        &viewport_frame_requests,
        &asset_preview_frame_requests,
        &game_view_frame_requests,
        build_tx.clone(),
        platform_build_tx,
        &active_build,
        &pending_play_after_build,
    );

    // Seed the File menu's Recent Projects rows from the persisted list (the
    // startup project was just registered above, so it appears first).
    refresh_recent_project_rows(&window, &launcher);

    wire_dock(
        &window,
        &dock,
        &host,
        &managed_editor,
        &viewport_frame_requests,
    );
    {
        let mut state = dock.borrow_mut();
        // Restore any saved layout for this project before the first solve.
        if let Some(open_project_root) = loaded_project_root(&host) {
            state.set_panel_availability(panel_availability_for_project(&open_project_root));
            state.bind_project(open_project_root);
        }
        state.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
        state.push_models(&window);
    }
    sync_viewport_context_from_dock(&window, &dock, &host, &viewport_frame_requests);

    // Live path: drive the headless engine renderer on a repeating timer. Each
    // tick resizes the offscreen target to the on-screen panel (reported via the
    // bridge), applies the editor camera (driven by the viewport input callbacks),
    // renders, and pushes the frame into the bridge's viewport-frame property. It
    // also pulls the profiler snapshot from the same engine ring buffer and syncs
    // the Profiler panel.
    let input = Rc::new(RefCell::new(ViewportInput::default()));
    wire_viewport_input(
        &window,
        &host,
        &renderer,
        &input,
        &playing,
        &play_backend,
        &viewport_frame_requests,
    );

    let weak = window.as_weak();
    let viewport_timer = slint::Timer::default();
    let mut last_tick = Instant::now();
    viewport_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(EDITOR_VIEWPORT_FRAME_INTERVAL_MS),
        {
            let renderer = Rc::clone(&renderer);
            let asset_preview_renderer = Rc::clone(&asset_preview_renderer);
            let play_renderer = Rc::clone(&play_renderer);
            let dock = Rc::clone(&dock);
            let input = Rc::clone(&input);
            let profiler_ui = Rc::clone(&profiler_ui);
            let play_state = Rc::clone(&play_state);
            let playing = Rc::clone(&playing);
            let paused = Rc::clone(&paused);
            let scrubbing = Rc::clone(&scrubbing);
            let play_backend = Rc::clone(&play_backend);
            let host = Rc::clone(&host);
            let viewport_frame_requests = Rc::clone(&viewport_frame_requests);
            let asset_preview_frame_requests = Rc::clone(&asset_preview_frame_requests);
            let game_view_frame_requests = Rc::clone(&game_view_frame_requests);
            let active_viewport_preview_key = Rc::clone(&active_viewport_preview_key);
            let active_asset_preview_key = Rc::clone(&active_asset_preview_key);
            let active_build = Rc::clone(&active_build);
            let pending_play_after_build = Rc::clone(&pending_play_after_build);
            let timer_project_root = Rc::clone(&project_root);
            // Moved (not cloned): this timer is the sole drain of the build channels.
            let build_rx = build_rx;
            let platform_build_rx = platform_build_rx;
            move || {
                let Some(window) = weak.upgrade() else {
                    return;
                };

                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f32();
                last_tick = now;

                // Drive the engine only when a visible surface needs it. Hidden
                // tab-stack panels stay mounted in the dock model but should not
                // keep the preview world rendering while the editor is idle.
                let (viewport_visible, asset_preview_visible, game_view_visible, profiler_visible) = {
                    let dock = dock.borrow();
                    (
                        dock.is_viewport_visible(),
                        dock.is_asset_preview_visible(),
                        dock.is_game_view_visible(),
                        dock.is_profiler_visible(),
                    )
                };
                let profiler_drives_render = {
                    let ui = profiler_ui.borrow();
                    profiler_visible && ui.enabled && ui.follow_live
                };
                let mut play_state_now = *play_state.borrow();
                let mut playing_now = play_state_now.is_active();
                // While paused, play mode is still active but the simulation is
                // held: we don't step and we don't drive the viewports
                // continuously (the last frame stays put). A Step request bumps the
                // frame-request counters to present a single advanced frame.
                let stepping = play_should_step_state(play_state_now);
                let fly_dir = input.borrow().fly_dir();
                let camera_flying = viewport_visible && fly_dir != Vec3::ZERO;
                let world_content_pending = viewport_visible
                    && viewport_needs_startup_render(&renderer.borrow().debug_stats());
                let asset_preview_content_pending = asset_preview_visible
                    && viewport_needs_startup_render(&asset_preview_renderer.borrow().debug_stats());
                let play_content_pending = game_view_visible
                    && viewport_needs_startup_render(&play_renderer.borrow().debug_stats());
                let drive_world_continuously =
                    profiler_drives_render || camera_flying || world_content_pending;
                let drive_asset_preview_continuously = asset_preview_content_pending;
                let drive_play_continuously =
                    (stepping && game_view_visible) || play_content_pending;

                let scale = window.window().scale_factor();
                let (world_w_log, world_h_log) = viewport_size_from_surfaces(&window);
                let (asset_w_log, asset_h_log) = asset_preview_size_from_surfaces(&window);
                let (play_w_log, play_h_log) = game_view_size_from_surfaces(&window);
                let world_surface =
                    ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
                let asset_surface =
                    ViewportSurfaceMetrics::from_logical(asset_w_log, asset_h_log, scale);
                let play_surface =
                    ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
                let bridge = window.global::<EditorBridge>();
                let game_view_profile_index = bridge.get_game_view_profile_index();
                let play_render_surface =
                    game_view_render_metrics(play_surface, game_view_profile_index, scale);
                let shared_game_view_render_surface = game_view_render_metrics_with_fallback(
                    play_surface,
                    world_surface,
                    game_view_profile_index,
                    scale,
                );

                let mut play_error: Option<String> = None;
                let mut preview_error: Option<String> = None;
                let mut asset_preview_error: Option<String> = None;
                let mut world_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
                let mut asset_preview_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
                let mut play_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
                let mut play_camera_status: Option<String> = None;
                let mut renderer_advanced = false;
                let mut live_frame: Option<LivePlayFrame> = None;
                // Step the runtime one fixed frame per tick while play mode is
                // running AND not paused -- the backend has no pause concept, so
                // simply not calling `step` holds the simulation. While paused the
                // last live frame stays loaded in the renderers and is re-presented
                // (see the renderer blocks below); we skip only the step here, not
                // the rest of the tick (log drain, dead-session check, profiler).
                if stepping && (viewport_visible || game_view_visible) {
                    let (stepped_frame, step_error) = step_play_world(
                        &window,
                        &play_backend,
                        &play_state,
                        &playing,
                        &paused,
                        shared_game_view_render_surface,
                    );
                    live_frame = stepped_frame;
                    play_error = step_error;
                    // `step_play_world` drops play mode if the session died.
                    play_state_now = *play_state.borrow();
                    playing_now = play_state_now.is_active();
                }
                let live_frame_available = live_frame.is_some();
                let viewport_live_snapshot_enabled =
                    viewport_should_consume_play_snapshot(play_state_now);
                let viewport_live_frame_available =
                    live_frame_available && viewport_live_snapshot_enabled;

                {
                    let mut r = renderer.borrow_mut();
                    let mut size_changed = false;
                    let preview_target_changed =
                        if let Some(metrics) = shared_game_view_render_surface {
                            let (target_width, target_height) = metrics.size();
                            r.set_screen_camera_preview_target(
                                target_width,
                                target_height,
                                metrics.scale_factor,
                            )
                        } else {
                            r.clear_screen_camera_preview_target()
                        };
                    if preview_target_changed {
                        request_viewport_frames(
                            &viewport_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                    }

                    // Match the offscreen target to the visible viewport panel, in
                    // device pixels. A resize requests one fresh frame; the previous
                    // frame is scaled into the new buffer until readback completes.
                    let viewport_render_size = viewport_visible
                        .then(|| viewport_render_metrics(world_surface, scale))
                        .flatten();
                    if let Some(metrics) = viewport_render_size {
                        let (dw, dh) = metrics.size();
                        let old_size = (r.width(), r.height());
                        r.resize_display(dw, dh, metrics.scale_factor);
                        if (dw, dh) != old_size {
                            size_changed = true;
                            request_viewport_frames(
                                &viewport_frame_requests,
                                VIEWPORT_SINGLE_FRAME_REQUEST,
                            );
                        }
                    }

                    let pending_readback = r.has_pending_readback();
                    let steady_edit_mode = editor_surface_can_poll_pending_readback(
                        drive_world_continuously,
                        viewport_live_frame_available,
                    );
                    if viewport_visible && pending_readback && steady_edit_mode {
                        if let Some(bytes) = r.poll_pending_frame() {
                            world_frame_to_sync = Some((bytes, r.width(), r.height()));
                            renderer_advanced = true;
                        }
                    } else {
                        let requested_frames = *viewport_frame_requests.borrow();
                        let should_render = editor_surface_should_render(
                            drive_world_continuously,
                            viewport_visible,
                            requested_frames,
                            size_changed,
                            viewport_live_frame_available,
                        );
                        if should_render {
                            if let Some(frame) =
                                live_frame.as_ref().filter(|_| viewport_live_snapshot_enabled)
                            {
                                if let Err(err) =
                                    r.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                                {
                                    play_error = Some(format!(
                                        "play world snapshot apply failed: {err}"
                                    ));
                                }
                            } else if !playing_now {
                                match sync_authoring_viewport_preview(
                                    &host,
                                    &mut r,
                                    &active_viewport_preview_key,
                                ) {
                                    Ok(changed) => {
                                        if changed {
                                            request_viewport_frames(
                                                &viewport_frame_requests,
                                                VIEWPORT_SETTLE_FRAME_REQUESTS,
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        preview_error = Some(err);
                                    }
                                }
                            }

                            if camera_flying {
                                r.fly_view(fly_dir, dt);
                            }

                            if !drive_world_continuously {
                                let mut requests = viewport_frame_requests.borrow_mut();
                                if *requests > 0 {
                                    *requests -= 1;
                                }
                            }

                            let bytes = r.render();
                            sync_viewport_view_mode(&window, r.view_mode());
                            if viewport_visible {
                                world_frame_to_sync = Some((bytes, r.width(), r.height()));
                            }
                            renderer_advanced = true;
                        }
                    }
                }
                {
                    let mut r = asset_preview_renderer.borrow_mut();
                    let mut size_changed = false;

                    let asset_preview_render_size = asset_preview_visible
                        .then(|| viewport_render_metrics(asset_surface, scale))
                        .flatten();
                    if let Some(metrics) = asset_preview_render_size {
                        let (dw, dh) = metrics.size();
                        let old_size = (r.width(), r.height());
                        r.resize_display(dw, dh, metrics.scale_factor);
                        if (dw, dh) != old_size {
                            size_changed = true;
                            request_viewport_frames(
                                &asset_preview_frame_requests,
                                VIEWPORT_SINGLE_FRAME_REQUEST,
                            );
                        }
                    }

                    let pending_readback = r.has_pending_readback();
                    let steady_edit_mode = !drive_asset_preview_continuously;
                    if asset_preview_visible && pending_readback && steady_edit_mode {
                        if let Some(bytes) = r.poll_pending_frame() {
                            asset_preview_frame_to_sync = Some((bytes, r.width(), r.height()));
                            renderer_advanced = true;
                        }
                    } else {
                        let requested_frames = *asset_preview_frame_requests.borrow();
                        let should_render = drive_asset_preview_continuously
                            || (asset_preview_visible && (requested_frames > 0 || size_changed));
                        if should_render {
                            if !playing_now {
                                match sync_asset_preview(
                                    &window,
                                    &host,
                                    &mut r,
                                    &active_asset_preview_key,
                                ) {
                                    Ok(changed) => {
                                        if changed {
                                            request_viewport_frames(
                                                &asset_preview_frame_requests,
                                                VIEWPORT_SETTLE_FRAME_REQUESTS,
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        asset_preview_error = Some(err);
                                    }
                                }
                            }

                            if !drive_asset_preview_continuously {
                                let mut requests = asset_preview_frame_requests.borrow_mut();
                                if *requests > 0 {
                                    *requests -= 1;
                                }
                            }

                            let bytes = r.render();
                            if asset_preview_visible {
                                asset_preview_frame_to_sync = Some((bytes, r.width(), r.height()));
                            }
                            renderer_advanced = true;
                        }
                    }
                }
                {
                    let mut r = play_renderer.borrow_mut();
                    let mut size_changed = false;

                    if let Some(metrics) = play_render_surface.filter(|_| game_view_visible) {
                        let (dw, dh) = metrics.size();
                        let old_size = (r.width(), r.height());
                        r.resize_display(dw, dh, metrics.scale_factor);
                        if (dw, dh) != old_size {
                            size_changed = true;
                            request_viewport_frames(
                                &game_view_frame_requests,
                                VIEWPORT_SINGLE_FRAME_REQUEST,
                            );
                        }
                    }

                    let pending_readback = r.has_pending_readback();
                    let steady_edit_mode = editor_surface_can_poll_pending_readback(
                        drive_play_continuously,
                        live_frame_available,
                    );
                    if game_view_visible && pending_readback && steady_edit_mode {
                        if let Some(bytes) = r.poll_pending_frame() {
                            play_frame_to_sync = Some((bytes, r.width(), r.height()));
                            play_camera_status = Some(r.runtime_camera_status());
                            renderer_advanced = true;
                        }
                    } else {
                        let requested_frames = *game_view_frame_requests.borrow();
                        let should_render = editor_surface_should_render(
                            drive_play_continuously,
                            game_view_visible,
                            requested_frames,
                            size_changed,
                            live_frame_available,
                        );
                        if should_render {
                            if let Some(frame) = live_frame.as_ref() {
                                if let Err(err) =
                                    r.apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                                {
                                    play_error = Some(format!(
                                        "game view snapshot apply failed: {err}"
                                    ));
                                }
                            } else if !playing_now && !*scrubbing.borrow() {
                                // While scrubbing the timeline, the play view (when
                                // visible alongside the world view) must not reload
                                // the authoring scene over the previewed pose --
                                // `preview_timeline_at` already loaded the sampled
                                // scene into this renderer.
                                match host.borrow().service().to_node_file() {
                                    Ok(world) => {
                                        if let Err(err) = r.reload_runtime_world(&world) {
                                            play_error =
                                                Some(format!("game view reload failed: {err}"));
                                        }
                                    }
                                    Err(err) => {
                                        play_error =
                                            Some(format!("game view serialize failed: {err}"));
                                    }
                                }
                            }

                            if !drive_play_continuously {
                                let mut requests = game_view_frame_requests.borrow_mut();
                                if *requests > 0 {
                                    *requests -= 1;
                                }
                            }

                            let bytes = r.render_runtime();
                            play_camera_status = Some(r.runtime_camera_status());
                            if game_view_visible {
                                play_frame_to_sync = Some((bytes, r.width(), r.height()));
                            }
                            renderer_advanced = true;
                        }
                    }
                }

                // Surface any play-step error to the console now the borrows are free.
                if let Some(msg) = play_error {
                    push_console_error(&window, &host, msg, "play");
                }
                if let Some(msg) = preview_error {
                    push_console_error(&window, &host, msg, "viewport");
                }
                if let Some(msg) = asset_preview_error {
                    push_console_error(&window, &host, msg, "asset preview");
                }
                if let Some((bytes, w, h)) = world_frame_to_sync {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &bytes, w, h,
                    );
                    sync_viewport_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
                }
                if let Some((bytes, w, h)) = asset_preview_frame_to_sync {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &bytes, w, h,
                    );
                    sync_asset_preview_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
                }
                if let Some((bytes, w, h)) = play_frame_to_sync {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &bytes, w, h,
                    );
                    sync_game_view_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
                }
                if let Some(status) = play_camera_status {
                    sync_game_view_camera_status_surfaces(&window, status);
                }

                // Refresh the profiler panel from the same engine's ring buffer
                // when it is visible and the renderer produced or consumed a frame.
                if profiler_visible && (profiler_drives_render || renderer_advanced) {
                    let (selected, follow_live, enabled) = {
                        let ui = profiler_ui.borrow();
                        let selected = if ui.follow_live { None } else { ui.selected };
                        (selected, ui.follow_live, ui.enabled)
                    };
                    let snapshot = renderer.borrow().profiler_snapshot(selected);
                    sync_profiler_surfaces(&window, &snapshot, follow_live, enabled);
                }

                // Drain engine `tracing` logs into the editor console so they appear
                // in the panel. Cheap when idle (an empty drain); only rebuilds the
                // console rows when new lines actually arrived.
                let logs = log_rx.drain(256);
                if !logs.is_empty() {
                    {
                        let mut host = host.borrow_mut();
                        for entry in &logs {
                            host.service_mut()
                                .push_console_entry(log_entry_to_console(entry));
                        }
                    }
                    sync_console(&window, &host);
                }

                // Drain finished background Build Scripts jobs. Each completion
                // applies its outcome into editor state and resolves the job on the
                // UI thread, then re-syncs the Tasks + Console surfaces and clears
                // the building flag.
                //
                // RACE GUARD: the user may have clicked Cancel between the build
                // thread finishing and this drain running. The cancel handler
                // ALREADY flipped the job to `Cancelled` (status changed, button
                // gone) and logged "Build cancelled." So before applying a
                // Success/Failure we re-read the job's current status: if it is
                // already `Cancelled`, we skip the apply entirely — we must NOT
                // overwrite a cancelled build's state with a stale success, nor
                // log a spurious failure over it. The `Cancelled` completion
                // variant is the explicit kill path (worker returned
                // BuildCancelled); the cancel handler already did the job-state
                // work, so the drain only clears `active_build` + the building
                // flag and re-syncs.
                let mut drained_build = false;
                while let Ok(completion) = build_rx.try_recv() {
                    drained_build = true;
                    let completion_job_id = match &completion {
                        BuildScriptsCompletion::Success { job_id, .. }
                        | BuildScriptsCompletion::Failure { job_id, .. }
                        | BuildScriptsCompletion::Cancelled { job_id } => *job_id,
                    };
                    let already_cancelled = host.borrow().service().jobs().iter().any(|job| {
                        job.id == completion_job_id && job.status == EditorJobStatus::Cancelled
                    });
                    let mut enter_play_after_build = false;
                    match completion {
                        // The user cancelled, or a result raced in after the
                        // cancel already flipped the job: leave the job terminal,
                        // apply nothing.
                        BuildScriptsCompletion::Cancelled { .. } => {}
                        _ if already_cancelled => {}
                        BuildScriptsCompletion::Success { job_id, outcome } => {
                            let result = apply_script_build_result_with_live_reload(
                                &window,
                                &host,
                                &play_backend,
                                &play_state,
                                &playing,
                                &paused,
                                &renderer,
                                &play_renderer,
                                &viewport_frame_requests,
                                &game_view_frame_requests,
                                timer_project_root.as_path(),
                                outcome,
                            );
                            let mut host = host.borrow_mut();
                            if result.status == EditorCommandStatus::Failed {
                                let kind =
                                    result.error_kind.unwrap_or(EditorCommandErrorKind::State);
                                host.service_mut().fail_job(job_id, kind, result.message);
                            } else {
                                host.service_mut().complete_job(job_id, result.message);
                                enter_play_after_build = pending_play_after_build
                                    .borrow()
                                    .is_some_and(|pending| pending == job_id);
                            }
                        }
                        BuildScriptsCompletion::Failure { job_id, error } => {
                            let kind = host
                                .borrow_mut()
                                .service_mut()
                                .apply_script_build_result(Err(error))
                                .error_kind
                                .unwrap_or(EditorCommandErrorKind::ExternalTool);
                            host.borrow_mut().service_mut().fail_job(
                                job_id,
                                kind,
                                "Script build failed.",
                            );
                        }
                    }
                    // This build settled: drop its cancel handle so a later cancel
                    // click finds no live build.
                    if active_build
                        .borrow()
                        .as_ref()
                        .is_some_and(|(id, _)| *id == completion_job_id)
                    {
                        *active_build.borrow_mut() = None;
                    }
                    if pending_play_after_build
                        .borrow()
                        .is_some_and(|pending| pending == completion_job_id)
                    {
                        *pending_play_after_build.borrow_mut() = None;
                        if enter_play_after_build {
                            if let Err(err) = enter_play(
                                &window,
                                &host,
                                &play_backend,
                                &play_state,
                                &playing,
                                &paused,
                                &renderer,
                                &play_renderer,
                                &viewport_frame_requests,
                                &game_view_frame_requests,
                                timer_project_root.as_path(),
                            ) {
                                push_console_error(&window, &host, err, "play");
                            }
                        }
                    }
                }
                if drained_build {
                    set_is_building_surfaces(&window, false);
                    let snapshot = host.borrow().service().snapshot();
                    sync_hints_surfaces(
                        &window,
                        &snapshot,
                        &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                    );
                }

                // Drain a background platform build (File > Build...). `Line`s
                // append to the Console as they stream in; `Done` resolves the
                // Tasks job and clears the building flag.
                //
                // Cancellation is decided by slot ownership, not job status: a
                // build is "still ours" iff its handle is still parked in
                // `active_build`. on_cancel_job clears the slot synchronously on
                // cancel, so a slot that no longer owns this job means it was
                // cancelled (or superseded) and we drop its messages. This is
                // immune to Clear Finished Jobs wiping the cancelled row out from
                // under a job-status scan.
                //
                // The per-tick line budget keeps a noisy build (a tool spewing
                // output) from monopolizing one UI frame: leftover lines drain on
                // the next 33ms tick. Only `Line`s count toward the budget; a
                // `Done` queued behind a full budget simply resolves one tick
                // later, which is imperceptible.
                const MAX_BUILD_LINES_PER_TICK: usize = 512;
                let mut platform_console = false;
                let mut platform_jobs = false;
                let mut platform_lines_drained = 0usize;
                while platform_lines_drained < MAX_BUILD_LINES_PER_TICK {
                    let message = match platform_build_rx.try_recv() {
                        Ok(message) => message,
                        Err(_) => break,
                    };
                    match message {
                        PlatformBuildMessage::Line { job_id, line } => {
                            platform_lines_drained += 1;
                            // Drop stragglers from a build that is no longer the
                            // active one so they cannot interleave under a
                            // different job (or after "Build cancelled.").
                            let owns = active_build
                                .borrow()
                                .as_ref()
                                .is_some_and(|(id, _)| *id == job_id);
                            if owns {
                                host.borrow_mut()
                                    .service_mut()
                                    .push_console_entry(ConsoleEntry::info(line, "build"));
                                platform_console = true;
                            }
                        }
                        PlatformBuildMessage::Done { job_id, result } => {
                            let still_active = active_build
                                .borrow()
                                .as_ref()
                                .is_some_and(|(id, _)| *id == job_id);
                            if still_active {
                                {
                                    let mut host = host.borrow_mut();
                                    let service = host.service_mut();
                                    match result {
                                        // Defensive: a Cancelled result means the
                                        // handle was tripped, which also clears the
                                        // slot, so this arm is normally unreachable
                                        // while still_active.
                                        Err(project::PlatformBuildError::Cancelled) => {}
                                        Ok(summary) => {
                                            service.push_console_entry(ConsoleEntry::info(
                                                format!("Build succeeded: {}.", summary.label),
                                                "build",
                                            ));
                                            service.complete_job(job_id, "Build complete.");
                                        }
                                        Err(error) => {
                                            service.push_console_entry(ConsoleEntry::error(
                                                error.to_string(),
                                                "build",
                                            ));
                                            service.fail_job(
                                                job_id,
                                                EditorCommandErrorKind::ExternalTool,
                                                "Build failed.",
                                            );
                                        }
                                    }
                                }
                                *active_build.borrow_mut() = None;
                                platform_console = true;
                            }
                            // Always re-enable the build surfaces (idempotent if the
                            // cancel handler already did) and re-sync the Jobs view.
                            set_is_building_surfaces(&window, false);
                            platform_jobs = true;
                        }
                    }
                }
                if platform_console || platform_jobs {
                    let mut hints = Vec::new();
                    if platform_jobs {
                        hints.push(EditorRefreshHint::Jobs);
                    }
                    if platform_console {
                        hints.push(EditorRefreshHint::Console);
                    }
                    let snapshot = host.borrow().service().snapshot();
                    sync_hints_surfaces(&window, &snapshot, &hints);
                }
            }
        },
    );

    // Optional live-control server: when `ACACIA_EDITOR_SHELL_SERVE=<socket>` is
    // set, expose the RUNNING editor over a Unix socket so an external MCP/agent
    // drives this window live (edits repaint here, not on a separate headless
    // host). Off by default -- a normal launch starts no thread and binds no
    // socket. The guard outlives `run()` so the socket is served for the window's
    // lifetime and removed on exit.
    let _control_guard = control::socket_path_from_env().and_then(|socket_path| {
        LIVE.with(|cell| {
            *cell.borrow_mut() = Some(LiveHandles {
                host: Rc::clone(&host),
                renderer: Rc::clone(&renderer),
                play_renderer: Rc::clone(&play_renderer),
                dock: Rc::clone(&dock),
                play_state: Rc::clone(&play_state),
                playing: Rc::clone(&playing),
                paused: Rc::clone(&paused),
                play_backend: Rc::clone(&play_backend),
                viewport_frame_requests: Rc::clone(&viewport_frame_requests),
                game_view_frame_requests: Rc::clone(&game_view_frame_requests),
                project_root: Rc::clone(&project_root),
                active_build: Rc::clone(&active_build),
                build_tx: build_tx.clone(),
            });
        });
        let weak = window.as_weak();
        let handler = move |line: &str| -> String {
            let line = line.to_owned();
            let weak = weak.clone();
            // Buffer of 1 so the posted reply never blocks the UI thread, even if
            // this request already timed out and dropped the receiver.
            let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1);
            let posted = slint::invoke_from_event_loop(move || {
                let reply = match weak.upgrade() {
                    Some(window) => control_dispatch_on_ui(&window, &line),
                    None => protocol::session_error_json("editor window is gone"),
                };
                let _ = tx.send(reply);
            });
            if posted.is_err() {
                return protocol::session_error_json("editor event loop is not running");
            }
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| protocol::session_error_json("editor did not respond in time"))
        };
        match control::spawn(socket_path.clone(), handler) {
            Ok(guard) => {
                eprintln!(
                    "acacia-editor-shell: live control server listening on {}",
                    socket_path.display()
                );
                Some(guard)
            }
            Err(err) => {
                eprintln!(
                    "acacia-editor-shell: failed to start live control server on {}: {err}",
                    socket_path.display()
                );
                None
            }
        }
    });

    window.show()?;
    request_startup_maximize(&window);
    // Recreate a real, fully-wired OS window for every panel restored as floating
    // from the saved layout. Done AFTER the main window is shown so each float
    // appears without stealing key focus from it; without this a panel saved
    // floating restored as a windowless ghost (open in the Window menu, no
    // window), recoverable only by toggling it off/on.
    restore_floating_panels(&window, &dock, &host);
    window.run()?;
    // Closing the editor mid-build must not orphan the `acacia` CLI / `dotnet`
    // (and their gradle/emulator/xcodebuild grandchildren). Both build kinds park
    // their child in this shared slot; cancel() kills it. Killing the direct child
    // is best-effort -- a SIGKILLed `acacia` can still leave reparented
    // grandchildren running -- but it reaps the heavy direct process the editor
    // spawned. (Full process-group reaping is tracked separately.)
    if let Some((_, handle)) = active_build.borrow_mut().take() {
        handle.cancel();
    }
    drop(viewport_timer);
    Ok(())
}

fn request_startup_maximize(window: &MainWindow) {
    window.window().set_maximized(true);
    maximize_native_window_to_visible_frame(window);
    let weak_window = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(100), move || {
        if let Some(window) = weak_window.upgrade() {
            window.window().set_maximized(true);
            maximize_native_window_to_visible_frame(&window);
        }
    });
}

#[cfg(target_os = "macos")]
fn maximize_native_window_to_visible_frame(window: &MainWindow) {
    let Some(main_thread) = objc2::MainThreadMarker::new() else {
        return;
    };
    let Some(screen) = objc2_app_kit::NSScreen::mainScreen(main_thread) else {
        return;
    };
    let screen_frame = screen.frame();
    let visible_frame = screen.visibleFrame();
    let top = screen_frame.size.height - (visible_frame.origin.y + visible_frame.size.height);
    let left = visible_frame.origin.x.round().max(0.0) as f32;
    let top = top.round().max(0.0) as f32;
    let width = visible_frame.size.width.round().max(1100.0) as f32;
    let height = visible_frame.size.height.round().max(720.0) as f32;

    window
        .window()
        .set_position(slint::LogicalPosition::new(left, top));
    window
        .window()
        .set_size(slint::LogicalSize::new(width, height));
}

#[cfg(not(target_os = "macos"))]
fn maximize_native_window_to_visible_frame(_window: &MainWindow) {}

/// Surface the world's unsaved-changes state through the native macOS
/// document-edited indicator (the dot inside the window's close button). The
/// Save button used to be the only "unsaved changes" cue in the chrome; with the
/// toolbar collapsed to a transport cluster, this routes the same signal to the
/// OS. Keyed to `snapshot.is_world_dirty` (the genuine "has unsaved edits" flag);
/// `can_save_world` only reports that *a* document is open, so it would pin the
/// dot on for the whole session. Called from every snapshot sync so the dot
/// tracks the state at each transition. No-op until the window has a native
/// handle (after `show()`), and `setDocumentEdited:` is idempotent so re-applying
/// the same value every sync is harmless. Main window only — floating panels are
/// not documents.
#[cfg(target_os = "macos")]
fn set_main_window_document_edited(window: &MainWindow, edited: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // Bind the Slint `WindowHandle` so the borrowed `raw_window_handle::WindowHandle`
    // (and the `RawWindowHandle` read out of it) does not outlive a temporary.
    let provider = window.window().window_handle();
    let Ok(handle) = provider.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // The AppKit handle points at the content NSView; its `window` is the
    // NSWindow we tag. SAFETY: the pointer is a live NSView owned by the Slint
    // winit backend for the duration of this call (we are on the UI thread, mid
    // event-loop), so retaining it and reading `window` is sound.
    let ns_view: &objc2_app_kit::NSView =
        unsafe { appkit.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    if let Some(ns_window) = ns_view.window() {
        ns_window.setDocumentEdited(edited);
    }
}

#[cfg(not(target_os = "macos"))]
fn set_main_window_document_edited(_window: &MainWindow, _edited: bool) {}

/// Whether the current world has unsaved edits. Read straight off the live
/// snapshot so the dirty prompt (File menu actions, quit) reflects the same
/// `is-world-dirty` the toolbar Save button gates on.
fn world_is_dirty(host: &Rc<RefCell<EditorHost>>) -> bool {
    host.borrow().service().snapshot().is_world_dirty
}

/// Resolve a discarding world action (New / Open / Close / quit) against the
/// unsaved-changes prompt. Returns `true` when the caller should proceed with
/// the swap, `false` when the user cancelled or the requested save failed.
///
/// When the world is clean the action proceeds with no dialog. When it is dirty
/// a native Yes/No/Cancel dialog asks whether to save first: Yes saves through
/// `run_command` (so the World hint repaints) and proceeds only if the save
/// succeeded, reporting any failure to the console and aborting; No discards and
/// proceeds; Cancel aborts. The dialog is the shell's only modal surface (there
/// is no in-window modal infrastructure), so it blocks the UI thread like the
/// file pickers do.
fn confirm_discard_unsaved_world(host: &Rc<RefCell<EditorHost>>, window: &MainWindow) -> bool {
    if !world_is_dirty(host) {
        return true;
    }
    match rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Unsaved Changes")
        .set_description("Save changes to the current world?")
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .show()
    {
        rfd::MessageDialogResult::Yes => {
            let result = run_command(host, window, |service| service.save_world());
            if result.status == EditorCommandStatus::Failed {
                // `save_world` already routed its error to the console; just abort
                // the swap so the user does not silently lose their edits.
                return false;
            }
            true
        }
        rfd::MessageDialogResult::No => true,
        _ => false,
    }
}

/// Recover the bare array field path from an inspector row's `field-key`. Header
/// rows already carry the bare name (`waypoints`); element rows carry an indexed
/// key (`waypoints[2]`) whose `[i]` suffix is stripped so both route to the same
/// array. Only a trailing `[...]` is removed, so indices on nested segments are
/// preserved.
fn array_path_from_field_key(field_key: &str) -> &str {
    match field_key.rfind('[') {
        Some(open) if field_key.ends_with(']') => &field_key[..open],
        _ => field_key,
    }
}

/// Map an inspector array-button op string + element index onto a
/// [`ComponentArrayOp`]. "insert" appends (index ignored); "remove" removes the
/// element at `index`; "move-up"/"move-down" shift it by one. Move-up at index 0
/// is a no-op (returns `None`) so the row's top element cannot move off the top;
/// move-down past the last element is left to the service, which rejects an
/// out-of-range `to` and reports it (the array length is not known here). An
/// unknown op or a negative index for a positional op returns `None`.
fn component_array_op_from(op: &str, index: i32) -> Option<ComponentArrayOp> {
    match op {
        "insert" => Some(ComponentArrayOp::Insert),
        "remove" if index >= 0 => Some(ComponentArrayOp::Remove(index as usize)),
        "move-up" if index > 0 => Some(ComponentArrayOp::Move {
            from: index as usize,
            to: (index - 1) as usize,
        }),
        "move-down" if index >= 0 => Some(ComponentArrayOp::Move {
            from: index as usize,
            to: (index + 1) as usize,
        }),
        _ => None,
    }
}

/// The single read-after-write seam for every editor action. Borrows the host
/// mutably, runs the command against the service, captures its refresh hints,
/// then reads a fresh snapshot — all while holding the borrow. The borrow is
/// dropped before `sync_hints` so the panel sync (and any re-entrant UI work it
/// triggers) never observes the `RefCell` as already-borrowed.
/// Decode whether `bit` (0-31) is set in a decimal `u32` layer-mask string. Kept
/// in Rust because Slint `int` is `i32` and cannot represent the high bit of a
/// `u32` mask; the inspector checklist seeds each checkbox through this query. A
/// malformed mask reads as all-clear, and an out-of-range bit is never set.
fn layer_mask_bit_set(raw_mask: &str, bit: i32) -> bool {
    if !(0..32).contains(&bit) {
        return false;
    }
    let mask = raw_mask.trim().parse::<u32>().unwrap_or(0);
    mask & (1u32 << bit) != 0
}

/// Repaint the panels named by `hints` and reflect a world-affecting edit into the
/// live viewport (the v1 phase-gate's "see it update in viewport" leg). Shared by
/// every editor action (`run_command`) and the live-control pump, so a wire edit
/// repaints exactly as a UI action does. The caller must hold no borrow of `host`
/// (this re-borrows it to read a fresh snapshot).
fn apply_refresh(window: &MainWindow, host: &Rc<RefCell<EditorHost>>, hints: &[EditorRefreshHint]) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, hints);
    // Mirror the current selection into the viewport so the transform gizmo
    // follows it. Cheap (just the id string); the gizmo reads the world position
    // from the preview world each frame, so this only needs to run on changes.
    REFLECT.with(|cell| {
        if let Some(handles) = cell.borrow().as_ref() {
            let id = snapshot.selected_node_id.clone();
            handles
                .renderer
                .borrow_mut()
                .set_selection((!id.is_empty()).then_some(id));
            if hints.contains(&EditorRefreshHint::World)
                || hints.contains(&EditorRefreshHint::Inspector)
                || hints.contains(&EditorRefreshHint::Assets)
            {
                let frames = if hints.contains(&EditorRefreshHint::World)
                    || hints.contains(&EditorRefreshHint::Assets)
                {
                    VIEWPORT_SETTLE_FRAME_REQUESTS
                } else {
                    VIEWPORT_SINGLE_FRAME_REQUEST
                };
                request_viewport_frames(&handles.viewport_frame_requests, frames);
                *handles.active_asset_preview_key.borrow_mut() = None;
                request_viewport_frames(&handles.asset_preview_frame_requests, frames);
                if hints.contains(&EditorRefreshHint::World) {
                    request_viewport_frames(
                        &handles.game_view_frame_requests,
                        VIEWPORT_SETTLE_FRAME_REQUESTS,
                    );
                }
            }
        }
    });
    if hints.contains(&EditorRefreshHint::World) {
        reflect_world_to_viewport(window, host);
    }
}

/// Install handlers for every action callback declared on the [`EditorBridge`]
/// global. Each editor handler upgrades the weak window, then routes through
/// [`run_command`] so the read-after-write and panel refresh happen in one
/// place. The profiler callbacks are the exception: they mutate shell-local UI
/// state (`profiler_ui`) or the live engine's profiler config (`renderer`) only,
/// and the per-frame timer re-syncs the panel, so they deliberately bypass
/// [`run_command`]. The pending reparent source is held here (UI-thread only) so
/// "Mark" / "Move Into" can be a deterministic two-step without drag-and-drop.
/// `project_root` is the project directory the asset import/move file dialogs
/// open in and rebase against.
fn wire_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    launcher: &Rc<LauncherService>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    managed_editor: &Rc<ManagedEditorDeclarations>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    platform_build_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
) {
    let reparent_source: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let bridge = window.global::<EditorBridge>();

    bridge.on_run_managed_command({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |command_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let command_id = command_id.to_string();
            if let Err(err) = crate::managed_editor::execute_command(command_id.as_str()) {
                push_console_error(
                    &window,
                    &host,
                    format!("managed command '{command_id}' failed: {err}"),
                    "managed editor",
                );
            }
        }
    });

    bridge.on_set_viewport_context({
        let host = Rc::clone(host);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            if !is_known_viewport_context_kind(kind.as_str()) {
                return;
            }
            set_viewport_context_kind_surfaces(&window, kind.as_str());
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
    });

    bridge.on_select_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, "world");
            let id = id.to_string();
            run_command(&host, &window, move |service| service.select_node(&id));
        }
    });

    // Typed-node creation: resolve the preset key to its base name + component
    // set, then create the node pre-fitted with those components as one undoable
    // command. An unknown key is a no-op (the menu only ever sends keys from the
    // preset table, so this is just defense in depth).
    bridge.on_create_node_preset({
        let host = Rc::clone(host);
        let managed_editor = Rc::clone(managed_editor);
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let key = key.to_string();
            let Some(declaration) = managed_editor
                .node_creations
                .iter()
                .find(|declaration| declaration.id == key)
            else {
                push_console_error(
                    &window,
                    &host,
                    format!("Create node failed: managed declaration '{key}' is not loaded."),
                    "world nodes",
                );
                return;
            };
            let Some(dimension) = declaration.dimension_kind() else {
                push_console_error(
                    &window,
                    &host,
                    format!(
                        "Create node failed: managed declaration '{}' has unsupported dimension '{}'.",
                        declaration.id, declaration.dimension
                    ),
                    "world nodes",
                );
                return;
            };
            let base_name = declaration.display_name.clone();
            let component_names = declaration
                .components
                .iter()
                .map(|component| component.stable_id.clone())
                .collect::<Vec<_>>();
            run_command(&host, &window, move |service| {
                let components = component_names
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                let (result, _) = service.create_node_with_preset(
                    &base_name,
                    &components,
                    dimension,
                );
                result
            });
        }
    });

    bridge.on_duplicate_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.duplicate_selected_node());
        }
    });

    // Snapshot the selected node's subtree into a reusable node asset under
    // `assets/node-assets/`, then reveal it in the browser so the user can rename
    // it inline. The default stem is the node's name normalized to a valid asset
    // stem and uniquified against the folder. A no-op when no node is selected
    // (the menu entry is also gated on a single selection).
    bridge.on_save_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (node_id, assets, node_name) = {
                let snapshot = host.borrow().service().snapshot();
                (
                    snapshot.selected_node_id,
                    snapshot.assets,
                    snapshot.selected_node_name,
                )
            };
            if node_id.is_empty() {
                return;
            }
            let name = unique_asset_stem(&assets, "node-assets", &node_asset_stem(&node_name));
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_node_asset(&node_id, &name);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "node-assets", &asset_id)
            });
        }
    });

    bridge.on_apply_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.apply_node_asset_overrides(&entity)
            });
        }
    });

    bridge.on_unpack_node_instance({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.unpack_node_instance(&entity)
            });
        }
    });

    // Delete the whole multi-selection (or the active node when nothing extra is
    // selected) in one command, then clear the selection set.
    bridge.on_delete_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let active = host.borrow().service().snapshot().selected_node_id;
            let ids = effective_selection(&window, &active);
            if ids.is_empty() {
                return;
            }
            let result = run_command(&host, &window, move |service| {
                let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
                service.delete_nodes(&refs)
            });
            // Only drop the selection set when something was actually deleted (a
            // refused root-delete keeps the highlight), and rebuild the rows so the
            // cleared set is reflected immediately rather than on the next command.
            if result.is_success() {
                window
                    .global::<EditorBridge>()
                    .set_world_hierarchy_selected_ids(string_model(Vec::new()));
                let snapshot = host.borrow().service().snapshot();
                sync_hierarchies_surfaces(&window, &snapshot);
            }
        }
    });

    // Modifier-aware selection that maintains the multi-selection set alongside
    // the active node (which still drives the inspector). The set is written to
    // the bridge *before* the active-node command runs, so the hierarchy re-sync
    // that command triggers reads the updated set.
    bridge.on_select_node_at({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id, additive, range| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            set_viewport_context_kind_surfaces(&window, "world");
            let id = id.to_string();
            let active = host.borrow().service().snapshot().selected_node_id;
            let visible = bridge
                .get_world_hierarchy_rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>();
            // Additive (Ctrl) extends the *live* selection, never a stale leftover
            // set from an unrelated command; Shift extends from the fixed anchor.
            let base = effective_selection(&window, &active);
            let anchor = bridge.get_world_hierarchy_anchor_id().to_string();
            let next = compute_selection(&id, additive, range, &anchor, &base, &visible);
            // Plain / Ctrl clicks reset the range anchor; Shift clicks keep it.
            if !range {
                bridge.set_world_hierarchy_anchor_id(SharedString::from(id.as_str()));
            }
            // The active node must be a member of the resulting set so the highlight
            // gate stays live (otherwise a Ctrl-remove would orphan the set).
            let next_active = active_after_selection(&next, &id);
            bridge.set_world_hierarchy_selected_ids(string_model(next.clone()));
            // Reflect the whole set into the host (active first) so the inspector
            // and snapshot track the multi-selection, not just the active node.
            let mut ordered = vec![next_active.clone()];
            ordered.extend(next.into_iter().filter(|node_id| node_id != &next_active));
            run_command(&host, &window, move |service| {
                service.select_nodes(&ordered)
            });
        }
    });

    // Expand/collapse is pure view-state: toggle the id in the bridge's collapsed
    // set and rebuild only the hierarchy rows (no editor command).
    bridge.on_toggle_expand({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, "world");
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_world_hierarchy_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_world_hierarchy_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
        }
    });

    // Per-row active/visibility toggle.
    bridge.on_set_node_active({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(&play_backend);
        let weak = window.as_weak();
        move |id, active| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            let live_node_id = id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_active(&id, active)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Commit a drag-and-drop reorder. The source carries its id; the target is a
    // visible row index resolved against the current rows model, then mapped to a
    // before/inside/after drop. Self/cycle/root-rule violations come back as a
    // failed command whose console hint still refreshes.
    bridge.on_drop_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |source_id, target_index, zone| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_world_hierarchy_drag_active(false);
            let source_id = source_id.to_string();
            let Some(target) = bridge
                .get_world_hierarchy_rows()
                .row_data(target_index.max(0) as usize)
            else {
                return;
            };
            let target_id = target.id.to_string();
            let position = match zone {
                0 => DropPosition::Before,
                2 => DropPosition::After,
                _ => DropPosition::Inside,
            };
            run_command(&host, &window, move |service| {
                service.move_node(&source_id, &target_id, position)
            });
        }
    });

    // The filter text changed; store it on the bridge and rebuild the rows.
    bridge.on_world_hierarchy_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_world_hierarchy_filter(value);
            set_viewport_context_kind_surfaces(&window, "world");
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
        }
    });

    bridge.on_asset_structure_filter_changed({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_asset_structure_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_toggle_asset_structure_expand({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_asset_structure_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_asset_structure_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_select_asset_structure_row({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let asset = bridge.get_asset_structure_selected_asset_id();
            bridge.set_asset_structure_selected_id(id.clone());
            let snapshot = host.borrow().service().snapshot();
            if snapshot
                .assets
                .iter()
                .any(|entry| entry.id == asset.as_str() && is_ui_document_preview_asset(entry))
            {
                bridge.set_ui_document_selected_asset_id(asset);
                bridge.set_ui_document_selected_element_id(id);
            }
            sync_hierarchies_surfaces(&window, &snapshot);
            sync_inspector_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_set_asset_preview_ui_mode({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |mode| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let mode = mode.clamp(0, 3);
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_preview_ui_mode(mode);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(
                &asset_preview_frame_requests,
                VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
    });

    // Live asset search. Stores the text on the bridge (so it survives command
    // refreshes and re-tabbed panels) and rebuilds only the asset grid via the
    // Assets refresh path, which reads the filter back in `set_assets`.
    bridge.on_asset_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_asset_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(&window, &snapshot, &[EditorRefreshHint::Assets]);
        }
    });

    bridge.on_rename_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let name = name.to_string();
            run_command(&host, &window, move |service| {
                service.rename_node(&node_id, &name)
            });
        }
    });

    // Inline Transform edits from the inspector. The widget reports its field
    // key ("position"/"rotation"/"scale") and the raw text; invalid input is
    // rejected by the service and reported to the console without mutating.
    bridge.on_edit_transform_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(&play_backend);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_transform_field(&node_id, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline component-field edits from the inspector's bool/enum/text widgets.
    // The widget reports the component key, the descriptor field name, and the
    // raw text; the service parses per the field type and rejects bad input to
    // the console without mutating.
    bridge.on_edit_component_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(&play_backend);
        let weak = window.as_weak();
        move |component, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let component = component.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_component_field(&node_id, &component, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Structure edits (insert / remove / move) on an expanded array field. The
    // dispatching row passes the inspector target node id directly, so this edits
    // the named node without touching the selection. `route` selects the write
    // path the row's own dispatch resolved ("script" routes to the script-array
    // mutation, anything else to the component-array mutation). `field_key` is
    // reduced to the bare array path; an unmappable op/index (e.g. move-up at the
    // top, an unknown op) silently no-ops here.
    bridge.on_edit_array({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(&play_backend);
        let weak = window.as_weak();
        move |route, node_id, component, field_key, op, index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = node_id.to_string();
            if node_id.is_empty() {
                return;
            }
            let Some(array_op) = component_array_op_from(&op, index) else {
                return;
            };
            let route = route.to_string();
            let component = component.to_string();
            let path = array_path_from_field_key(&field_key).to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                if route == "script" {
                    service.mutate_node_script_array(&node_id, &component, &path, array_op)
                } else {
                    service.mutate_node_component_array(&node_id, &component, &path, array_op)
                }
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline script-field edits from the inspector's bool/text widgets. The
    // widget reports the script key, the serialized field name, and the raw
    // text; the service coerces it to the existing value's type and rejects bad
    // input to the console without mutating.
    bridge.on_edit_script_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(&play_backend);
        let weak = window.as_weak();
        move |script, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let script = script.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_script_field(&node_id, &script, &field, &value)
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    // Inline edits of an editable asset field from the inspector (currently
    // material `.acaciadata` sources). The inspector target is the asset, so the
    // target id is the asset id; `field` is the row's raw TOML key with no
    // section prefix. The service validates and journals the edit and rejects
    // bad input to the console without mutating.
    bridge.on_edit_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if asset_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_asset_field(&asset_id, &field, &value)
            });
        }
    });

    // Inline edits of a project-settings field from the inspector. The inspector
    // target is the project-settings target (empty target id), so the field-key
    // already carries the category prefix editor-core assigned
    // (`"physics/gravity"`, indexed `"layers/layer_names[3]"`) and is forwarded
    // verbatim. The service validates/clamps against the field's schema, rewrites
    // just the edited key in the provider's `ProjectSettings/<key>.acaciadata`
    // file, journals it for undo/redo, and reports bad input to the console
    // without mutating.
    bridge.on_edit_project_setting({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let field = field.to_string();
            let value = value.to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let result = service.set_project_setting(&field, &value);
                note_settings_apply_on_next_play(service, &result, playing_now);
                result
            });
        }
    });

    bridge.on_select_ui_element({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            bridge.set_ui_document_selected_asset_id(asset);
            bridge.set_ui_document_selected_element_id(element);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_edit_ui_element_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_element_field(&asset, &element, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, href, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            let asset = asset.to_string();
            let href = href.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_stylesheet_field(&asset, &href, &field, &value)
            });
        }
    });

    bridge.on_edit_ui_style_property({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, element, property, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let property = property.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_ui_document_style_property(&asset, &element, &property, &value)
            });
        }
    });

    bridge.on_edit_node_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, node, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(node.clone());
            let asset = asset.to_string();
            let node = node.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_node_asset_node_field(&asset, &node, &field, &value)
            });
        }
    });

    bridge.on_edit_css_stylesheet_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_structure_selected_asset_id(asset.clone());
            bridge.set_asset_structure_selected_id(field.clone());
            let asset = asset.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_css_stylesheet_field(&asset, &field, &value)
            });
        }
    });

    bridge.on_insert_ui_template({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset, parent, template| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let asset_id = asset.to_string();
            let parent_id = parent.to_string();
            let template_key = template.to_string();
            let (result, inserted_id) = {
                let mut host = host.borrow_mut();
                host.service_mut()
                    .insert_ui_document_template(&asset_id, &parent_id, &template_key)
            };
            if result.is_success() {
                if let Some(inserted_id) = inserted_id {
                    bridge.set_ui_document_selected_asset_id(SharedString::from(asset_id.as_str()));
                    bridge.set_ui_document_selected_element_id(SharedString::from(
                        inserted_id.as_str(),
                    ));
                    bridge.set_asset_structure_selected_asset_id(SharedString::from(
                        asset_id.as_str(),
                    ));
                    bridge
                        .set_asset_structure_selected_id(SharedString::from(inserted_id.as_str()));
                }
            }
            apply_refresh(&window, &host, &result.refresh_hints);
        }
    });

    bridge.on_prepare_ui_document_authoring({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset.to_string();
            run_command(&host, &window, move |service| {
                service.prepare_ui_document_authoring_ids(&asset_id)
            });
        }
    });

    bridge.on_toggle_ui_document_section({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_section_collapsed(!bridge.get_ui_document_section_collapsed());
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // Pure per-row decode for the layer-mask checklist (window-local, like the
    // floating copy in `dock_floating_panel`).
    bridge.on_layer_mask_bit_set(|raw_mask, bit| layer_mask_bit_set(raw_mask.as_str(), bit));

    // Toggle one bit of a layer-mask field from the inspector checklist. The bit
    // flip is computed here in `u32` (Slint `int` is `i32`, so the high bit cannot
    // round-trip through Slint arithmetic); the resulting mask is committed
    // through the SAME service write the row's plain-value commit uses, so the
    // edit is journaled and undone identically to a typed value. `route` selects
    // which write path applies, matching the inspector row's own dispatch.
    bridge.on_edit_layer_mask_bit({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |route, component, field_key, raw_mask, bit, checked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Bits outside the 32-layer range are ignored; the mask parse falls
            // back to 0 so a malformed raw value clears to a known state rather
            // than aborting the edit.
            if !(0..32).contains(&bit) {
                return;
            }
            let current = raw_mask.trim().parse::<u32>().unwrap_or(0);
            let bit_value = 1u32 << bit;
            let new_mask = if checked {
                current | bit_value
            } else {
                current & !bit_value
            };
            let value = new_mask.to_string();
            let route = route.to_string();
            let component = component.to_string();
            let field_key = field_key.to_string();
            let target_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let needs_target = route != "project-settings";
                if needs_target && target_id.is_empty() {
                    return EditorCommandResult::no_op(
                        "no inspector target for layer-mask edit",
                        "edit-layer-mask-bit",
                        Vec::new(),
                    );
                }
                match route.as_str() {
                    "script" => {
                        service.set_node_script_field(&target_id, &component, &field_key, &value)
                    }
                    "asset" => service.set_asset_field(&target_id, &field_key, &value),
                    "project-settings" => {
                        let result = service.set_project_setting(&field_key, &value);
                        note_settings_apply_on_next_play(service, &result, playing_now);
                        result
                    }
                    // Default route is a node component field.
                    _ => {
                        service.set_node_component_field(&target_id, &component, &field_key, &value)
                    }
                }
            });
        }
    });

    bridge.on_set_inspector_locked({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |locked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_locked(locked)
            });
        }
    });

    bridge.on_set_inspector_debug({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |debug| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_debug(debug)
            });
        }
    });

    bridge.on_component_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_component_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // A reference picker opened. Picker-open state is MAIN-owned: set the kind /
    // asset-kind (and reset the search filter) on the MAIN bridge, then
    // sync_inspector_surfaces mirrors them to every window through
    // copy_bridge_view_state before each window's sink computes its options. A
    // floating window forwards this here, so a floating picker reads the same
    // main-owned state and never has its kind clobbered by the view-state mirror.
    bridge.on_reference_picker_opened({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, asset_kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_reference_kind(kind);
            bridge.set_reference_asset_kind(asset_kind);
            bridge.set_reference_filter(SharedString::new());
            // Fresh picker = fully expanded (empty collapsed set), on the
            // main-owned state so the view-state mirror distributes it.
            bridge.set_reference_collapsed_folders(string_model(Vec::new()));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    bridge.on_reference_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_reference_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    // Expand/collapse a picker folder is pure view-state: flip the folder's
    // membership in the collapsed set (empty = fully expanded, so the first
    // toggle collapses) and re-push the picker options. Mirrors `on_toggle_expand`.
    bridge.on_reference_toggle_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let path = path.to_string();
            let mut collapsed = id_vec(&bridge.get_reference_collapsed_folders());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == path) {
                collapsed.remove(pos);
            } else {
                collapsed.push(path);
            }
            bridge.set_reference_collapsed_folders(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    bridge.on_attach_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            let value = value.to_string();
            let bridge = window.global::<EditorBridge>();
            let node_id = bridge.get_inspector_target_id().to_string();
            if node_id.is_empty() {
                return;
            }
            bridge.set_component_filter(SharedString::new());
            if kind == "Script" {
                run_command(&host, &window, move |service| {
                    service.attach_script_to_node(&node_id, &value)
                });
            } else {
                run_command(&host, &window, move |service| {
                    service.attach_component_to_node(&node_id, &value)
                });
            }
        }
    });

    bridge.on_detach_script({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |script| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let script = script.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.detach_script_from_node(&node_id, &script)
            });
        }
    });

    bridge.on_remove_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.remove_component_from_node(&node_id, &component)
            });
        }
    });

    bridge.on_reset_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reset_component_on_node(&node_id, &component)
            });
        }
    });

    bridge.on_set_script_enabled({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |script, enabled| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let script = script.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.set_script_enabled_on_node(&node_id, &script, enabled)
            });
        }
    });

    // Collapsible-section fold toggles. Pure UI state owned by the editor core:
    // an Inspector-only refresh, never pushed to the undo history.
    bridge.on_toggle_section_fold({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |fold_key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let fold_key = fold_key.to_string();
            run_command(&host, &window, move |service| {
                service.toggle_section_fold(&fold_key)
            });
        }
    });

    bridge.on_set_all_sections_folded({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |collapsed| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_all_sections_folded(collapsed)
            });
        }
    });

    // Revert one overridden node_asset-instance property to the node_asset baseline. The
    // row reports (component, field); the entity is the current selection.
    bridge.on_revert_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |component, field| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let field = field.to_string();
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.revert_instance_property(&entity, &component, &field)
            });
        }
    });

    // Revert every override on the selected node's node instance.
    bridge.on_revert_all({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.revert_all_instance_overrides(&entity)
            });
        }
    });

    // Step 1 of reparent: remember the currently selected node as the source and
    // surface which node is marked via a small status prop. No command runs.
    bridge.on_mark_reparent_source({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (selected_id, selected_name) = {
                let host = host.borrow();
                let snapshot = host.service().snapshot();
                (snapshot.selected_node_id, snapshot.selected_node_name)
            };
            if selected_id.is_empty() {
                *reparent_source.borrow_mut() = None;
                window
                    .global::<EditorBridge>()
                    .set_reparent_mark_status(SharedString::from(""));
            } else {
                window
                    .global::<EditorBridge>()
                    .set_reparent_mark_status(SharedString::from(
                        reparent_mark_status(&selected_name).as_str(),
                    ));
                *reparent_source.borrow_mut() = Some(selected_id);
            }
        }
    });

    // Step 2 of reparent: attach the marked source under the current selection,
    // then clear the mark. A rejected move (cycle / single-root / stale id) comes
    // back as a `Failed` result whose hints still include `Console`, so the same
    // `run_command` path refreshes the console with the failure.
    bridge.on_move_into_selected({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(source) = reparent_source.borrow().clone() else {
                return;
            };
            let target = host.borrow().service().snapshot().selected_node_id;
            if target.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reparent_node(&source, Some(&target))
            });
            *reparent_source.borrow_mut() = None;
            window
                .global::<EditorBridge>()
                .set_reparent_mark_status(SharedString::from(""));
        }
    });

    wire_project_actions(window, host, project_root, launcher);

    // Quit-time guard on the main window. A clean world closes immediately; a
    // dirty one raises the same Yes/No/Cancel prompt: Yes saves (and keeps the
    // window open if the save fails so edits are not lost), No discards, Cancel
    // stays. This is the editor's only on-close hook -- the floating panels keep
    // their own handler that re-docks instead of closing.
    window.window().on_close_requested({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return CloseRequestResponse::HideWindow;
            };
            if !world_is_dirty(&host) {
                return CloseRequestResponse::HideWindow;
            }
            match rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Unsaved Changes")
                .set_description("Save changes to the current world before quitting?")
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show()
            {
                rfd::MessageDialogResult::Yes => {
                    let result = run_command(&host, &window, |service| service.save_world());
                    if result.status == EditorCommandStatus::Failed {
                        // Save failed (error already on the console); keep the
                        // window open so the user does not lose their edits.
                        CloseRequestResponse::KeepWindowShown
                    } else {
                        CloseRequestResponse::HideWindow
                    }
                }
                rfd::MessageDialogResult::No => CloseRequestResponse::HideWindow,
                _ => CloseRequestResponse::KeepWindowShown,
            }
        }
    });

    // Escape shortcut: drop the active node selection and the hierarchy
    // multi-selection set, mirroring how delete-node clears the set after a
    // successful delete so the cleared selection shows immediately.
    bridge.on_clear_selection({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_world_hierarchy_selected_ids(string_model(Vec::new()));
            run_command(&host, &window, |service| service.clear_selection());
        }
    });

    // Return keyboard focus to the main window's root FocusScope after a text
    // field blurs. Slint's clear-focus() leaves window focus on nothing, so
    // without this the global shortcuts go dead until the next click.
    bridge.on_restore_root_focus({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_give_root_focus();
            }
        }
    });

    // Focus THIS window's own root scope. Wired locally (not through the floating
    // forwarders) so each window re-arms its own root: popup search fields call
    // it before show() so Slint captures the root scope as the popup's
    // focus-item-in-parent and every close path restores focus here, clearing
    // text-input-focused and unwedging the window's focus chain.
    bridge.on_focus_window_root({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_give_root_focus();
            }
        }
    });

    // A field gained/lost keyboard focus. The native macOS menu bar is
    // per-OS-window, so every window's Edit-menu gate (Undo/Redo/Duplicate/
    // Delete/Rename) must see the same flag: fan it out to the main window and
    // every floating panel window, not just the emitting one. Floating windows
    // forward their `set-text-focus` here, so this is the single fan-out point.
    bridge.on_set_text_focus({
        let weak = window.as_weak();
        move |focused| {
            if let Some(window) = weak.upgrade() {
                set_text_input_focused_surfaces(&window, focused);
            }
        }
    });

    wire_play_actions(
        window,
        host,
        project_root,
        renderer,
        play_renderer,
        dock,
        play_backend,
        play_state,
        playing,
        paused,
        viewport_frame_requests,
        game_view_frame_requests,
        active_build,
        pending_play_after_build,
        &build_tx,
    );

    wire_build_actions(
        window,
        host,
        project_root,
        dock,
        active_build,
        &build_tx,
        &platform_build_tx,
    );

    wire_game_view_actions(window);

    bridge.on_select_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            run_command(&host, &window, move |service| service.select_asset(&id));
        }
    });

    bridge.on_open_reference_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            if id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| service.select_asset(&id));
        }
    });

    // Switch the inspector to the project-settings target from the Window menu.
    // This is plain view-mode state in editor-core: it repopulates the inspector
    // with one section per injected settings category and survives a refresh; a
    // later node/asset selection clears it and restores the normal inspector.
    bridge.on_select_project_settings({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.select_project_settings()
            });
        }
    });

    // Scope the asset browser to a folder (left-pane click). "" selects the root.
    // An Assets-only refresh that re-filters the grid and re-points the breadcrumb.
    bridge.on_select_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let path = path.to_string();
            run_command(&host, &window, move |service| {
                service.set_asset_browser_folder(&path)
            });
        }
    });

    // Import opens a native file picker rooted at the project. The chosen path is
    // rebased to a project-relative string when it lands inside the project;
    // otherwise the absolute path is passed so the service rejects it and reports
    // the error to the console (its error path includes a `Console` hint).
    bridge.on_import_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| service.import_asset(&arg));
        }
    });

    bridge.on_reimport_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reimport_asset(&asset_id)
            });
        }
    });

    bridge.on_reimport_stale_assets({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.reimport_stale_assets());
        }
    });

    bridge.on_refresh_assets({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.refresh_assets());
        }
    });

    // "Create" menu. Each wire creates an asset under a fixed folder with a
    // uniquified default name, then scopes the browser to that folder and selects
    // the new asset so the user can rename it inline via the selection strip.
    bridge.on_create_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let snapshot = host.borrow().service().snapshot();
            let parent = snapshot.asset_browser_folder.clone();
            let name = unique_folder_name(&snapshot.assets, &parent, "NewFolder");
            let folder = join_asset_folder(&parent, &name);
            run_command(&host, &window, move |service| {
                let mut result = service.create_asset_folder(&parent, &name);
                if result.status != EditorCommandStatus::Failed {
                    merge_command_hints(&mut result, service.set_asset_browser_folder(&folder));
                }
                result
            });
        }
    });

    bridge.on_create_material({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_material() {
                tracing::warn!("Material creation is unavailable: acacia-render is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "materials", "Material");
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_material(&name, [1.0, 1.0, 1.0, 1.0]);
                reveal_created_asset(service, result, "materials", &asset_id.unwrap_or_default())
            });
        }
    });

    bridge.on_create_data_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |type_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let type_name = type_name.to_string();
            let assets = host.borrow().service().snapshot().assets;
            // Seed the file stem from the type's short name so a created LootData is
            // `LootData.acaciadata`, uniquified against existing data assets.
            let name = unique_asset_stem(&assets, "data", &type_name);
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_data_asset(&type_name, &name);
                reveal_created_asset(service, result, "data", &asset_id.unwrap_or_default())
            });
        }
    });

    bridge.on_create_animation_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window
                .global::<EditorBridge>()
                .get_can_create_animation_clip()
            {
                tracing::warn!(
                    "Animation clip creation is unavailable: acacia-animation is not enabled"
                );
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "animations", "AnimationClip");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_animation_clip(&name, 1.0, 30.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "animations", &asset_id)
            });
        }
    });

    bridge.on_create_timeline({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_timeline() {
                tracing::warn!("Timeline creation is unavailable: acacia-timeline is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "timelines", "Timeline");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_timeline(&name, 5.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "timelines", &asset_id)
            });
        }
    });

    bridge.on_animation_set_sample_rate({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().animation_panel else {
                    return EditorCommandResult::no_op(
                        "Select an animation clip asset to edit sample rate.",
                        "animation",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation context is read-only.",
                        "animation",
                        Vec::new(),
                    );
                }
                match view.clip_kind.as_str() {
                    "AnimationClip2D" => {
                        service.animation_clip2d_set_sample_rate(&view.asset_id, &value)
                    }
                    "AnimationClip3D" => {
                        service.animation_clip3d_set_sample_rate(&view.asset_id, &value)
                    }
                    _ => EditorCommandResult::no_op(
                        "Selected animation clip kind has no sample-rate editor.",
                        "animation",
                        Vec::new(),
                    ),
                }
            });
        }
    });

    bridge.on_animation_set_key_duration({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |index, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().animation_panel else {
                    return EditorCommandResult::no_op(
                        "Select an animation clip asset to edit key duration.",
                        "animation",
                        Vec::new(),
                    );
                };
                if !view.editable || view.clip_kind != "AnimationClip2D" {
                    return EditorCommandResult::no_op(
                        "Selected animation context is read-only.",
                        "animation",
                        Vec::new(),
                    );
                }
                let Ok(key_index) = usize::try_from(index) else {
                    return EditorCommandResult::no_op(
                        "Select an animation key to edit duration.",
                        "animation",
                        Vec::new(),
                    );
                };
                service.animation_clip2d_set_key_duration(&view.asset_id, key_index, &value)
            });
        }
    });

    // --- Timeline authoring (M3). Each action targets the selected timeline; the
    // asset id is resolved from the snapshot inside the command closure so the
    // Slint callbacks stay data-light (they carry only track/clip ids and times).
    bridge.on_timeline_add_track({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to add a track.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                let name = format!("Track {}", view.tracks.len() + 1);
                service.timeline_add_track(&view.asset_id, &name, "TransformPosition")
            });
        }
    });

    bridge.on_timeline_add_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to add a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                // Append after the track's last clip so the new clip does not
                // land on top of an existing one.
                let start = view
                    .clips
                    .iter()
                    .filter(|clip| clip.track_id == track_id)
                    .map(|clip| clip.start + clip.duration)
                    .fold(0.0_f32, f32::max);
                service.timeline_add_clip(&view.asset_id, &track_id, f64::from(start), 1.0)
            });
        }
    });

    bridge.on_timeline_remove_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to remove a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                service.timeline_remove_clip(&view.asset_id, &track_id, &clip_id)
            });
        }
    });

    bridge.on_timeline_move_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id, start| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to move a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                service.timeline_move_clip(&view.asset_id, &track_id, &clip_id, f64::from(start))
            });
        }
    });

    bridge.on_timeline_trim_clip({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |track_id, clip_id, start, duration| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let track_id = track_id.to_string();
            let clip_id = clip_id.to_string();
            run_command(&host, &window, move |service| {
                let Some(view) = service.snapshot().timeline_panel else {
                    return EditorCommandResult::no_op(
                        "Select a timeline to trim a clip.",
                        "timeline",
                        Vec::new(),
                    );
                };
                if !view.editable {
                    return EditorCommandResult::no_op(
                        "Selected animation clip is read-only in Timeline.",
                        "timeline",
                        Vec::new(),
                    );
                }
                service.timeline_trim_clip(
                    &view.asset_id,
                    &track_id,
                    &clip_id,
                    f64::from(start),
                    f64::from(duration),
                )
            });
        }
    });

    // Edit-time scrub preview (M4). Dragging the playhead fires `timeline-scrub`
    // continuously: each event samples the selected timeline at that time and
    // folds the resulting transforms onto the viewport's preview scene WITHOUT
    // mutating editor state (no `run_command`, no journal, no asset rewrite).
    // Releasing fires `timeline-scrub-end`, which restores the authored scene.
    bridge.on_timeline_scrub({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |time| {
            if weak.upgrade().is_none() {
                return;
            }
            preview_timeline_at(&host, time);
        }
    });

    bridge.on_timeline_scrub_end({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            end_timeline_scrub(&window, &host);
        }
    });

    bridge.on_create_ui_document({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_ui_document() {
                tracing::warn!("UI document creation is unavailable: acacia-ui is not enabled");
                return;
            }
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "ui", "UIDocument");
            run_command(&host, &window, move |service| {
                let (result, path) = service.create_ui_document(&name);
                let asset_id = path
                    .map(|path| asset_id_for_path(service, &path))
                    .unwrap_or_default();
                reveal_created_asset(service, result, "ui", &asset_id)
            });
        }
    });

    bridge.on_create_script({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "scripts", "NewScript");
            run_command(&host, &window, move |service| {
                let result = service.create_script_asset(&name);
                let asset_id = asset_id_for_path(service, &format!("assets/scripts/{name}.cs"));
                reveal_created_asset(service, result, "scripts", &asset_id)
            });
        }
    });

    bridge.on_create_primitive_mesh({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |shape| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window
                .global::<EditorBridge>()
                .get_can_create_primitive_mesh()
            {
                tracing::warn!(
                    "Primitive mesh creation is unavailable: acacia-render3d is not enabled"
                );
                return;
            }
            let shape = shape.to_string();
            let base = match shape.as_str() {
                "cube" => "Cube",
                "sphere" => "Sphere",
                "plane" => "Plane",
                "capsule" => "Capsule",
                _ => "Mesh",
            };
            let assets = host.borrow().service().snapshot().assets;
            let name = unique_asset_stem(&assets, "meshes", base);
            run_command(&host, &window, move |service| {
                let (result, asset_id) = service.create_primitive_mesh(&shape, &name);
                reveal_created_asset(service, result, "meshes", &asset_id.unwrap_or_default())
            });
        }
    });

    bridge.on_rename_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |new_name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let new_name = new_name.to_string();
            run_command(&host, &window, move |service| {
                service.rename_asset(&asset_id, &new_name)
            });
        }
    });

    bridge.on_set_asset_labels({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |labels| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = host.borrow().service().snapshot().selected_asset_id;
            if asset_id.is_empty() {
                return;
            }
            let labels = parse_labels(labels.as_str());
            run_command(&host, &window, move |service| {
                service.set_asset_labels(&asset_id, labels)
            });
        }
    });

    // Move opens a native save dialog seeded with the current asset name. The
    // chosen destination is rebased to a project-relative path; an outside-project
    // pick is passed through so the service rejects it and reports to the console.
    bridge.on_move_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let (asset_id, current_name) = {
                let h = host.borrow();
                let snap = h.service().snapshot();
                let name = snap
                    .assets
                    .iter()
                    .find(|a| a.id == snap.selected_asset_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_default();
                (snap.selected_asset_id, name)
            };
            if asset_id.is_empty() {
                return;
            }
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&current_name)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| {
                service.move_asset(&asset_id, &arg)
            });
        }
    });

    bridge.on_delete_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.delete_selected_asset());
        }
    });

    // Open the selected asset in the OS default application. The asset's
    // project-relative path is resolved from the snapshot and joined onto the
    // project root before handing the absolute path to `opener`. Outcome is
    // reported to the console so the action is visible in-app; the
    // `open_selected_asset` service method is intentionally left in place for the
    // host route.
    bridge.on_open_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&host, project_root.as_path())
            else {
                return;
            };
            match opener::open(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    &host,
                    format!("Opened {relative} in the default app."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::error(format!("Failed to open {relative}: {err}"), "assets"),
                ),
            }
        }
    });

    // Reveal the selected asset in the OS file manager (Finder on macOS, via
    // `open -R`) with the file selected. Path resolution and console reporting
    // mirror Open above.
    bridge.on_reveal_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some((relative, absolute)) = selected_asset_paths(&host, project_root.as_path())
            else {
                return;
            };
            match opener::reveal(&absolute) {
                Ok(()) => push_console_info(
                    &window,
                    &host,
                    format!("Revealed {relative} in the file manager."),
                    "assets",
                ),
                Err(err) => push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::error(format!("Failed to reveal {relative}: {err}"), "assets"),
                ),
            }
        }
    });

    // Instantiate the selected node-asset into the world. When exactly one node is
    // selected it becomes the parent; otherwise the instance is created as a root.
    // On success the new node is selected and the world is refreshed so it appears
    // in the hierarchy and viewport. The menu entry is gated on a "Node" asset
    // (the canonical registry/importer kind for a `.acacia` node file).
    bridge.on_instantiate_node_asset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (asset_path, asset_kind, selected_node) = {
                let snapshot = host.borrow().service().snapshot();
                let (path, kind) = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == snapshot.selected_asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default();
                (path, kind, snapshot.selected_node_id)
            };
            if asset_path.is_empty() || asset_kind != "Node" {
                return;
            }
            let parent = (!selected_node.is_empty()).then_some(selected_node);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    // Cross-panel drop: an Assets-panel asset row was dropped onto a hierarchy
    // node row. The drop carries the asset id and the target node id. Only node
    // assets ("Node") instantiate -- under the dropped-on node, as one
    // undoable command; any other asset kind is rejected with a console note and
    // no world mutation. This mirrors the menu-driven `on_instantiate_node_asset`
    // gate, parenting under the drop target rather than the active selection.
    bridge.on_drop_asset_onto_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |asset_id, target_node_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let target_node_id = target_node_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                // The dropped id resolved to no asset (e.g. a stale drag after a
                // database refresh); nothing to do, but say so rather than fail.
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the hierarchy.",
                        "world",
                    ),
                );
                return;
            }
            let parent = (!target_node_id.is_empty()).then_some(target_node_id);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    bridge.on_drop_asset_onto_viewport({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let weak = window.as_weak();
        move |asset_id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let (asset_path, asset_kind) = {
                let snapshot = host.borrow().service().snapshot();
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default()
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind != "Node" {
                push_console_entry_synced(
                    &window,
                    &host,
                    ConsoleEntry::warn(
                        "Only node assets can be dropped into the viewport.",
                        "world",
                    ),
                );
                return;
            }
            let position = renderer.borrow().drop_position_at(x as f32, y as f32);
            run_command(&host, &window, move |service| {
                match service.instantiate_node_asset_at(&asset_path, None, position) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        merge_command_hints(&mut result, service.select_node(&new_node_id));
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    wire_console_actions(window, host, renderer);
    wire_profiler_actions(window, profiler_ui, renderer);
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the host.
fn load_initial_world(host: &Rc<RefCell<EditorHost>>) -> Result<Option<NodeFile>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        let world = toml::from_str::<NodeFile>(&text)
            .map_err(|err| format!("failed to parse ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        return Ok(Some(world));
    }
    match host.borrow().service().to_node_file() {
        Ok(world) => Ok(Some(world)),
        Err(err) => Err(format!("could not serialize the editor world: {err}")),
    }
}

fn configure_viewport_project_assets(
    renderer: &mut ViewportRenderer,
    project_root: &Path,
) -> Result<(), String> {
    match project_runtime_data_dir(project_root) {
        Some(data_dir) => {
            renderer.mount_asset_data_dir(data_dir.clone()).map_err(|err| {
                format!(
                    "failed to mount viewport asset data at {}: {err}",
                    data_dir.display()
                )
            })?;
            Ok(())
        }
        None => Err(format!(
            "no built runtime asset data found under {}; imported 2D assets will not resolve until the project is built",
                project_root.join("build").display()
        )),
    }
}

fn project_runtime_data_dir(project_root: &Path) -> Option<PathBuf> {
    let triple = host_target_triple()?;
    let build_root = project_root.join("build").join(triple);
    [build_root.join("dev/data"), build_root.join("release/data")]
        .into_iter()
        .find(|dir| dir.join("catalog.bin").exists())
}

fn host_target_triple() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => Some("aarch64-apple-darwin"),
        ("x86_64", "macos") => Some("x86_64-apple-darwin"),
        ("aarch64", "linux") => Some("aarch64-unknown-linux-gnu"),
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        ("x86_64", "windows") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

fn viewport_content_ready(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 || stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    !expects_2d_content
        || stats.prepared_viewable_atlases > 0
        || stats.prepared_tile_viewable_atlases > 0
}

fn viewport_needs_startup_render(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 {
        return true;
    }
    if stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    expects_2d_content
        && stats.prepared_viewable_atlases == 0
        && stats.prepared_tile_viewable_atlases == 0
}

/// Non-blank flag + mean luminance (0..=1) of a tightly packed RGBA8 buffer, used
/// by smoke mode to report whether the viewport rendered visible content.
fn summarize(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.chunks_exact(4) {
        if &px[0..3] != first {
            non_blank = true;
        }
        luma_sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        count += 1;
    }
    let mean = if count > 0 {
        (luma_sum / count as f64) / 255.0
    } else {
        0.0
    };
    (non_blank, mean as f32)
}

/// Compose the "Marked: <name>" cue shown after the reparent source is set,
/// falling back to a generic label when the node has no display name.
fn reparent_mark_status(selected_name: &str) -> String {
    if selected_name.is_empty() {
        "Marked: (unnamed node)".to_string()
    } else {
        format!("Marked: {selected_name}")
    }
}

/// Wrap a list of owned ids into a Slint `[string]` model for a bridge property.
fn string_model(values: Vec<String>) -> ModelRc<SharedString> {
    let rows = values
        .into_iter()
        .map(SharedString::from)
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}

/// Collect a Slint `[string]` model into owned ids.
fn id_vec(model: &ModelRc<SharedString>) -> Vec<String> {
    model.iter().map(|value| value.to_string()).collect()
}

/// The set of node ids an operation should act on: the multi-selection set when
/// it is "live" (contains the active node), otherwise just the active node, or
/// nothing when there is no active node. Keeps a stale set from leaking into an
/// operation after an unrelated command moved the active node out of it.
fn effective_selection(window: &MainWindow, active: &str) -> Vec<String> {
    let set = id_vec(
        &window
            .global::<EditorBridge>()
            .get_world_hierarchy_selected_ids(),
    );
    if !active.is_empty() && set.iter().any(|id| id == active) {
        set
    } else if active.is_empty() {
        Vec::new()
    } else {
        vec![active.to_string()]
    }
}

/// Resolve a click on `clicked` into the next multi-selection set:
/// - shift (`range`): the contiguous run between the anchor and the clicked row
///   in the current visible order;
/// - ctrl (`additive`): toggle the clicked id in the existing set;
/// - plain: a single-element set.
fn compute_selection(
    clicked: &str,
    additive: bool,
    range: bool,
    anchor: &str,
    current: &[String],
    visible: &[String],
) -> Vec<String> {
    if range && !anchor.is_empty() {
        if let (Some(start), Some(end)) = (
            visible.iter().position(|id| id == anchor),
            visible.iter().position(|id| id == clicked),
        ) {
            let (low, high) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            return visible[low..=high].to_vec();
        }
        return vec![clicked.to_string()];
    }
    if additive {
        let mut set = current.to_vec();
        if let Some(pos) = set.iter().position(|id| id == clicked) {
            set.remove(pos);
        } else {
            set.push(clicked.to_string());
        }
        return set;
    }
    vec![clicked.to_string()]
}

/// Resolve a viewport click-pick into the next multi-selection set. 3D space has
/// no row order, so a modifier-held (`additive`) click always *toggles* the
/// picked node in/out of the current set (matching the hierarchy's Ctrl/Cmd
/// behavior), and an additive click on empty space (`picked` is `None`) keeps
/// the current selection. A plain (non-additive) click replaces the set with the
/// picked node, or leaves it unchanged when nothing was picked (today's empty-
/// click behavior). The caller decides `additive` from `shift || control` (Slint
/// maps Cmd to `control` on macOS).
fn viewport_selection_toggle(
    picked: Option<&str>,
    current: &[String],
    additive: bool,
) -> Vec<String> {
    match (additive, picked) {
        (true, Some(picked)) => {
            let mut set = current.to_vec();
            if let Some(pos) = set.iter().position(|id| id == picked) {
                set.remove(pos);
            } else {
                set.push(picked.to_string());
            }
            set
        }
        (true, None) => current.to_vec(),
        (false, Some(picked)) => vec![picked.to_string()],
        (false, None) => current.to_vec(),
    }
}

/// Pick the active node after a selection change. It must be a member of the new
/// set so the highlight gate ("set is honored only when it contains the active
/// node") stays live: the clicked id when it survived, else a remaining member,
/// else the clicked id as the single active selection when Ctrl-remove emptied
/// the set.
fn active_after_selection(next: &[String], clicked: &str) -> String {
    if next.iter().any(|id| id == clicked) {
        clicked.to_string()
    } else if let Some(last) = next.last() {
        last.clone()
    } else {
        clicked.to_string()
    }
}

fn build_startup_host(
    project_root: &Path,
    strict: bool,
) -> Result<EditorHost, Box<dyn std::error::Error>> {
    match build_host(project_root) {
        Ok(host) => Ok(host),
        Err(err) if strict => Err(err),
        Err(err) => {
            let mut host = EditorHost::with_service(EditorService::new());
            host.set_component_manifest_resolver(resolve_component_manifest_for_project);
            host.set_component_manifest(build_builtin_manifest());
            host.service_mut().push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {err}"),
                "project",
            ));
            Ok(host)
        }
    }
}

/// Build the in-process editor host from the startup project. The built-in
/// component manifest is injected after construction so the inspector renders
/// typed component rows, and it is re-applied by the host across project
/// open/create. Opening is read-only display; the world is never saved.
fn build_host(project_root: &Path) -> Result<EditorHost, Box<dyn std::error::Error>> {
    let (service, _info) = EditorService::open_project(project_root).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!(
                "could not open editor project at {}: {err}",
                project_root.display()
            ),
        )
    })?;
    let service = service.with_settings_categories(project_settings_categories());
    let mut host = EditorHost::with_service(service);
    host.set_component_manifest_resolver(resolve_component_manifest_for_project);
    host.set_component_manifest(resolve_component_manifest_for_project(project_root)?);
    Ok(host)
}

fn resolve_component_manifest_for_project(
    project_root: &Path,
) -> Result<acacia_api_desc::DescriptorManifest, String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    Ok(build_builtin_manifest_for_packages(&packages))
}

/// Resolve the startup project. `ACACIA_EDITOR_PROJECT` is the explicit launch
/// setting used for dogfooding real projects; without it the shell opens the
/// bundled default sample relative to this crate's manifest dir.
fn startup_project_path() -> PathBuf {
    std::env::var_os("ACACIA_EDITOR_PROJECT")
        .map(PathBuf::from)
        .unwrap_or_else(default_project_path)
}

fn default_project_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/scaffold-project")
}

/// Read the center pixel's RGBA from a tightly packed RGBA8 buffer.
fn center_pixel(bytes: &[u8], width: u32, height: u32) -> [u8; 4] {
    let cx = width / 2;
    let cy = height / 2;
    let idx = ((cy * width + cx) * 4) as usize;
    if idx + 4 <= bytes.len() {
        [bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3]]
    } else {
        [0, 0, 0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::play_session::{play_chrome_state, play_session_state_label, PlayChromeState};
    use super::{
        active_after_selection, array_path_from_field_key, build_target_for_project,
        component_array_op_from, compute_selection, editor_package_capabilities_for_project,
        editor_surface_can_poll_pending_readback, editor_surface_should_render,
        enabled_build_targets_for_project, encode_png, game_view_profile, game_view_profile_labels,
        game_view_render_metrics, game_view_render_metrics_with_fallback, host_target_index,
        host_target_token, layer_mask_bit_set, managed_menu_entries,
        missing_editor_packages_for_project, node_asset_stem, node_create_menu_entries,
        note_settings_apply_on_next_play, panel_point_to_buffer_px, parse_labels, parse_live_route,
        play_can_step_one_state, play_key_name, play_should_step_state, play_text_input,
        project_path_matches_current, project_relative_path, project_settings_categories,
        render_authoring_capabilities_for_project, reparent_mark_status,
        save_world_as_filename_seed, ui_document_preview_world, unique_asset_stem,
        unique_folder_name, viewport_selection_toggle, viewport_should_consume_play_snapshot,
        world_open_argument, AssetEntry, ComponentArrayOp, EditorCommandErrorKind,
        EditorCommandResult, EditorPackageCapabilities, EditorRefreshHint, EditorService,
        LiveRoute, LiveSurface, PlayAction, PlaySessionState, RenderBufferMetrics,
        UiDocumentPreviewMode, ViewportSurfaceMetrics,
    };
    use crate::managed_editor::{
        AssetActionDeclaration, AssetImporterDeclaration, AssetPreviewProviderDeclaration,
        CommandDeclaration, ComponentTypeDeclaration, EditorOverlayDeclaration,
        EditorToolDeclaration, EditorWindowDeclaration, InspectorEditorDeclaration,
        ManagedEditorDeclarations, ManagedTypeDeclaration, MenuItemDeclaration,
        NodeCreationDeclaration, ShortcutDeclaration,
    };
    use slint::Model;
    use std::path::{Path, PathBuf};

    fn asset_at(path: &str) -> AssetEntry {
        AssetEntry::new(format!("id-{path}"), "name", "TextAsset", path)
    }

    fn write_package_test_project(project: &Path, packages: &[&str]) {
        let enabled = packages
            .iter()
            .map(|package| format!("\"{package}\""))
            .collect::<Vec<_>>()
            .join(", ");
        std::fs::write(
            project.join("acacia.toml"),
            format!(
                r#"[project]
name = "package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
            ),
        )
        .unwrap();
    }

    #[test]
    fn vendored_heroicons_have_visible_svg_paint_fallbacks() {
        let icons_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/icons");
        let mut checked = 0usize;
        for entry in std::fs::read_dir(&icons_dir).expect("ui/icons must be readable") {
            let path = entry.expect("icon entry must be readable").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
                continue;
            }
            checked += 1;
            let source = std::fs::read_to_string(&path).expect("icon SVG must be readable");
            assert!(
                !source.contains("currentColor"),
                "{} must use explicit SVG paint so icons remain visible when Slint does not resolve CSS currentColor",
                path.display()
            );
            assert!(
                source.contains("fill=\"#ffffff\""),
                "{} must have a visible SVG fill fallback",
                path.display()
            );
            for line in source.lines().filter(|line| line.contains("<path")) {
                assert!(
                    line.contains("fill=\"#ffffff\"") || line.contains("stroke=\"#ffffff\""),
                    "{} has an unpainted SVG path: {line}",
                    path.display()
                );
            }
        }
        assert!(checked > 0, "ui/icons must contain vendored Heroicon SVGs");

        let ui_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
        let icon_component = std::fs::read_to_string(ui_dir.join("icons.slint"))
            .expect("icons.slint must be readable");
        let mut png_references = 0usize;
        for line in icon_component
            .lines()
            .filter(|line| line.contains("@image-url(\"icons"))
        {
            let marker = "@image-url(\"";
            let start = line.find(marker).expect("image-url marker must exist") + marker.len();
            let end = line[start..]
                .find('"')
                .expect("image-url path must be terminated")
                + start;
            let reference = &line[start..end];
            png_references += 1;
            assert!(
                reference.starts_with("icons-png/") && reference.ends_with(".png"),
                "Slint icon runtime references must use rasterized PNG Heroicons, got {reference}"
            );
            assert!(
                ui_dir.join(reference).exists(),
                "Slint icon runtime reference is missing: {reference}"
            );
            let png = std::fs::read(ui_dir.join(reference))
                .expect("Slint icon runtime PNG must be readable");
            assert!(
                png.len() > 26 && &png[0..8] == b"\x89PNG\r\n\x1a\n",
                "Slint icon runtime reference must be a PNG: {reference}"
            );
            assert_eq!(
                png[25], 6,
                "Slint icon runtime PNGs must be RGBA color type 6: {reference}"
            );
        }
        assert!(
            png_references > 0,
            "icons.slint must register rasterized Heroicon PNGs"
        );
        assert!(
            !icon_component.contains("colorize:"),
            "Heroicon PNGs must render directly; Image.colorize produced blank native-shell glyphs"
        );
        assert!(
            icon_component.contains("export component Icon inherits Rectangle"),
            "Icon must wrap Image in a Rectangle so caller-provided source is not clobbered by inherited Image state"
        );
        assert!(
            !icon_component.contains("export component Icon inherits Image"),
            "Icon must not inherit Image; that path produced blank native-shell glyphs"
        );
    }

    #[test]
    fn managed_menu_entries_are_built_from_valid_command_declarations() {
        let declarations = ManagedEditorDeclarations {
            windows: Vec::<EditorWindowDeclaration>::new(),
            commands: vec![CommandDeclaration {
                id: "acacia.tests.command".to_string(),
                display_name: "Plugin Command".to_string(),
                category: "Tests".to_string(),
                description: "Runs a plugin command.".to_string(),
            }],
            menu_items: vec![
                MenuItemDeclaration {
                    path: "Tests/Plugin Command".to_string(),
                    command_id: "acacia.tests.command".to_string(),
                    order: 20,
                },
                MenuItemDeclaration {
                    path: "Tests/Missing".to_string(),
                    command_id: "acacia.tests.missing".to_string(),
                    order: 10,
                },
            ],
            shortcuts: Vec::<ShortcutDeclaration>::new(),
            node_creations: Vec::<NodeCreationDeclaration>::new(),
            tools: Vec::<EditorToolDeclaration>::new(),
            asset_actions: Vec::<AssetActionDeclaration>::new(),
            asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
            asset_importers: Vec::<AssetImporterDeclaration>::new(),
            asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
            overlays: Vec::<EditorOverlayDeclaration>::new(),
            inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
            build_processors: Vec::<ManagedTypeDeclaration>::new(),
            loaded_plugin_assemblies: Vec::new(),
        };

        let rows = managed_menu_entries(&declarations);

        assert_eq!(rows.row_count(), 1);
        let row = rows.row_data(0).expect("managed menu row");
        assert_eq!(row.title.as_str(), "Tests/Plugin Command");
        assert_eq!(row.command_id.as_str(), "acacia.tests.command");
    }

    #[test]
    fn node_create_menu_entries_are_filtered_by_enabled_packages() {
        let declarations = ManagedEditorDeclarations {
            windows: Vec::<EditorWindowDeclaration>::new(),
            commands: Vec::<CommandDeclaration>::new(),
            menu_items: Vec::<MenuItemDeclaration>::new(),
            shortcuts: Vec::<ShortcutDeclaration>::new(),
            node_creations: vec![
                NodeCreationDeclaration {
                    id: "acacia.create.general".to_string(),
                    menu_path: "Create/General Node".to_string(),
                    display_name: "General Node".to_string(),
                    dimension: "general".to_string(),
                    components: Vec::new(),
                    icon_id: "square-3-stack-3d".to_string(),
                    order: 0,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.node2d".to_string(),
                    menu_path: "Create/Node2D".to_string(),
                    display_name: "Node2D".to_string(),
                    dimension: "2d".to_string(),
                    components: Vec::new(),
                    icon_id: "rectangle-group".to_string(),
                    order: 5,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.node3d".to_string(),
                    menu_path: "Create/Node3D".to_string(),
                    display_name: "Node3D".to_string(),
                    dimension: "3d".to_string(),
                    components: Vec::new(),
                    icon_id: "cube".to_string(),
                    order: 6,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.camera2d".to_string(),
                    menu_path: "Create/Camera2D".to_string(),
                    display_name: "Camera2D".to_string(),
                    dimension: "2d".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "Camera2D".to_string(),
                        display_name: "Camera2D".to_string(),
                    }],
                    icon_id: "camera".to_string(),
                    order: 10,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.camera3d".to_string(),
                    menu_path: "Create/Camera3D".to_string(),
                    display_name: "Camera3D".to_string(),
                    dimension: "3d".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "Camera3D".to_string(),
                        display_name: "Camera3D".to_string(),
                    }],
                    icon_id: "camera".to_string(),
                    order: 20,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.ui.panel".to_string(),
                    menu_path: "Create/UI/Panel".to_string(),
                    display_name: "Panel".to_string(),
                    dimension: "general".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "UICanvas".to_string(),
                        display_name: "UICanvas".to_string(),
                    }],
                    icon_id: "rectangle-group".to_string(),
                    order: 30,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.ui.button".to_string(),
                    menu_path: "Create/UI/Button".to_string(),
                    display_name: "Button".to_string(),
                    dimension: "general".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "UICanvas".to_string(),
                        display_name: "UICanvas".to_string(),
                    }],
                    icon_id: "rectangle-group".to_string(),
                    order: 40,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.ui.label".to_string(),
                    menu_path: "Create/UI/Label".to_string(),
                    display_name: "Label".to_string(),
                    dimension: "general".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "UICanvas".to_string(),
                        display_name: "UICanvas".to_string(),
                    }],
                    icon_id: "document-text".to_string(),
                    order: 50,
                    placement: "none".to_string(),
                },
                NodeCreationDeclaration {
                    id: "acacia.create.ui.image".to_string(),
                    menu_path: "Create/UI/Image".to_string(),
                    display_name: "Image".to_string(),
                    dimension: "general".to_string(),
                    components: vec![ComponentTypeDeclaration {
                        stable_id: "UICanvas".to_string(),
                        display_name: "UICanvas".to_string(),
                    }],
                    icon_id: "photo".to_string(),
                    order: 60,
                    placement: "none".to_string(),
                },
            ],
            tools: Vec::<EditorToolDeclaration>::new(),
            asset_actions: Vec::<AssetActionDeclaration>::new(),
            asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
            asset_importers: Vec::<AssetImporterDeclaration>::new(),
            asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
            overlays: Vec::<EditorOverlayDeclaration>::new(),
            inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
            build_processors: Vec::<ManagedTypeDeclaration>::new(),
            loaded_plugin_assemblies: Vec::new(),
        };
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-render2d", "acacia-ui"])
                .unwrap();
        let manifest = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages);

        let rows = node_create_menu_entries(&declarations, &manifest);
        let titles = (0..rows.row_count())
            .map(|index| rows.row_data(index).unwrap().title.to_string())
            .collect::<Vec<_>>();

        assert_eq!(
            titles,
            vec![
                "General Node",
                "Node2D",
                "Camera2D",
                "UI/Panel",
                "UI/Button",
                "UI/Label",
                "UI/Image"
            ]
        );
        assert!(!titles.iter().any(|title| title == "Node3D"));
        assert!(!titles.iter().any(|title| title == "Camera3D"));
    }

    #[test]
    fn unique_asset_stem_uses_base_when_folder_is_empty() {
        assert_eq!(unique_asset_stem(&[], "materials", "Material"), "Material");
    }

    #[test]
    fn layer_mask_bit_set_decodes_each_bit_u32_safe() {
        // Low bits decode straightforwardly.
        assert!(layer_mask_bit_set("5", 0));
        assert!(!layer_mask_bit_set("5", 1));
        assert!(layer_mask_bit_set("5", 2));
        // The high bit (bit 31) overflows `i32`; the decode stays in `u32` so it
        // round-trips. `2147483648` == 1 << 31.
        assert!(layer_mask_bit_set("2147483648", 31));
        assert!(!layer_mask_bit_set("2147483648", 30));
        // u32::MAX has every bit set.
        assert!(layer_mask_bit_set("4294967295", 0));
        assert!(layer_mask_bit_set("4294967295", 31));
        // Out-of-range bits and malformed masks read as clear.
        assert!(!layer_mask_bit_set("5", 32));
        assert!(!layer_mask_bit_set("5", -1));
        assert!(!layer_mask_bit_set("not-a-number", 0));
    }

    #[test]
    fn build_targets_are_filtered_by_enabled_platform_packages() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(
            temp.path(),
            &[
                "acacia-platform-build",
                "acacia-platform-macos",
                "acacia-platform-android",
            ],
        );

        let targets = enabled_build_targets_for_project(temp.path()).unwrap();
        let tokens = targets
            .iter()
            .map(|target| target.token)
            .collect::<Vec<_>>();
        assert_eq!(tokens, vec!["macos", "android"]);
        assert!(!tokens.contains(&"linux"));
        assert_eq!(
            build_target_for_project(temp.path(), 0).unwrap().label,
            "macOS"
        );
        assert!(
            build_target_for_project(temp.path(), 1)
                .unwrap()
                .run_supported
        );
    }

    #[test]
    fn platform_build_package_alone_has_no_targets() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(temp.path(), &["acacia-platform-build"]);

        let targets = enabled_build_targets_for_project(temp.path()).unwrap();
        assert!(targets.is_empty());
        assert!(build_target_for_project(temp.path(), 0).is_err());
    }

    #[test]
    fn build_target_out_of_range_is_explicit_error() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(temp.path(), &["acacia-platform-macos"]);

        assert!(build_target_for_project(temp.path(), 99).is_err());
        assert!(build_target_for_project(temp.path(), -1).is_err());
    }

    #[test]
    fn host_target_index_selects_host_when_enabled() {
        let temp = tempfile::tempdir().unwrap();
        let package = match host_target_token() {
            "windows" => "acacia-platform-windows",
            "macos" => "acacia-platform-macos",
            "linux" => "acacia-platform-linux",
            other => panic!("unexpected host target token {other}"),
        };
        write_package_test_project(temp.path(), &[package]);

        let index = host_target_index(temp.path()).unwrap();
        assert_eq!(
            build_target_for_project(temp.path(), index).unwrap().token,
            host_target_token()
        );
    }

    #[test]
    fn render_authoring_capabilities_follow_render_packages() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(temp.path(), &["acacia-render2d"]);
        assert_eq!(
            render_authoring_capabilities_for_project(temp.path()).unwrap(),
            (true, true, false)
        );

        write_package_test_project(temp.path(), &["acacia-render3d"]);
        assert_eq!(
            render_authoring_capabilities_for_project(temp.path()).unwrap(),
            (true, false, true)
        );

        write_package_test_project(temp.path(), &["acacia-render"]);
        assert_eq!(
            render_authoring_capabilities_for_project(temp.path()).unwrap(),
            (true, false, false)
        );

        write_package_test_project(temp.path(), &["acacia-ui"]);
        assert_eq!(
            render_authoring_capabilities_for_project(temp.path()).unwrap(),
            (true, false, false)
        );
    }

    fn item_has_presence_condition(source: &str, title: &str, condition: &str) -> bool {
        let marker = format!("title: \"{title}\";");
        let Some(title_pos) = source.find(&marker) else {
            return false;
        };
        let prefix = &source[..title_pos];
        let condition_marker = format!("if {condition}: MenuItem");
        let Some(condition_pos) = prefix.rfind(&condition_marker) else {
            return false;
        };
        title_pos.saturating_sub(condition_pos) < 160
    }

    #[test]
    fn file_new_world_menu_items_are_package_gated_in_every_menu_bar() {
        for source in [
            include_str!("../ui/main.slint"),
            include_str!("../ui/dock/region.slint"),
        ] {
            assert!(
                item_has_presence_condition(source, "3D World", "EditorBridge.can-create-world-3d"),
                "3D world creation must be absent without the render3d package"
            );
            assert!(
                item_has_presence_condition(source, "2D World", "EditorBridge.can-create-world-2d"),
                "2D world creation must be absent without the render2d package"
            );
        }
    }

    #[test]
    fn package_owned_asset_and_build_menu_items_are_gated_in_every_menu_bar() {
        for source in [
            include_str!("../ui/main.slint"),
            include_str!("../ui/dock/region.slint"),
        ] {
            assert!(
                item_has_presence_condition(source, "Build…", "EditorBridge.can-open-build-window"),
                "Build window entry must be absent without acacia-platform-build"
            );
            assert!(
                item_has_presence_condition(
                    source,
                    "New Material",
                    "EditorBridge.can-create-material"
                ),
                "material creation must be absent without acacia-render"
            );
            assert!(
                item_has_presence_condition(
                    source,
                    "New Animation Clip",
                    "EditorBridge.can-create-animation-clip"
                ),
                "animation clip creation must be absent without acacia-animation"
            );
            assert!(
                item_has_presence_condition(
                    source,
                    "New Timeline",
                    "EditorBridge.can-create-timeline"
                ),
                "timeline creation must be absent without acacia-timeline"
            );
            assert!(
                item_has_presence_condition(
                    source,
                    "New UI Document",
                    "EditorBridge.can-create-ui-document"
                ),
                "UI document creation must be absent without acacia-ui"
            );
            assert!(
                item_has_presence_condition(
                    source,
                    "New Cube",
                    "EditorBridge.can-create-primitive-mesh"
                ),
                "primitive mesh creation must be absent without acacia-render3d"
            );
        }
    }

    #[test]
    fn package_capability_sync_sets_asset_creation_flags() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(temp.path(), &["acacia-render2d", "acacia-ui"]);

        let capabilities = editor_package_capabilities_for_project(temp.path());

        assert_eq!(
            capabilities,
            EditorPackageCapabilities {
                can_open_build_window: false,
                can_create_material: true,
                can_create_animation_clip: false,
                can_create_timeline: false,
                can_create_ui_document: true,
                can_create_primitive_mesh: false,
            }
        );

        write_package_test_project(
            temp.path(),
            &[
                "acacia-timeline",
                "acacia-platform-build",
                "acacia-render3d",
            ],
        );
        let capabilities = editor_package_capabilities_for_project(temp.path());

        assert_eq!(
            capabilities,
            EditorPackageCapabilities {
                can_open_build_window: true,
                can_create_material: true,
                can_create_animation_clip: true,
                can_create_timeline: true,
                can_create_ui_document: false,
                can_create_primitive_mesh: true,
            }
        );
    }

    #[test]
    fn editor_package_manifest_reports_direct_launch_missing_packages() {
        let temp = tempfile::tempdir().unwrap();
        write_package_test_project(temp.path(), &["acacia-render3d"]);
        let core =
            acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
        let manifest = acacia_engine_packages::EditorPackageBuildManifest::new("core", &core);

        let missing = missing_editor_packages_for_project(&manifest, temp.path()).unwrap();

        assert_eq!(
            missing,
            vec!["acacia-render".to_string(), "acacia-render3d".to_string()]
        );
    }

    #[test]
    fn viewport_view_mode_switch_is_owned_by_shared_rendering() {
        let source = include_str!("../ui/panels/viewport.slint");
        let view_group = source
            .find("view-group := HorizontalLayout")
            .expect("viewport view mode group must exist");
        let group_source = &source[view_group..];

        assert!(
            source.contains("if EditorBridge.can-use-render-view-mode: Rectangle")
                && source.contains("EditorBridge.set-viewport-view-mode(0)")
                && source.contains("EditorBridge.set-viewport-view-mode(1)"),
            "the 2D/3D viewport view switch must be owned by shared acacia-render"
        );
        assert!(
            !group_source.contains("can-create-world-2d")
                && !group_source.contains("can-create-world-3d")
                && !group_source.contains("render2d")
                && !group_source.contains("render3d"),
            "viewport view-mode buttons must not be gated by render2d/render3d world creation"
        );
    }

    #[test]
    fn unique_asset_stem_skips_taken_stems_ignoring_extension_and_case() {
        let assets = [
            asset_at("assets/materials/Material.acaciadata"),
            asset_at("assets/materials/material2.acaciadata"),
            asset_at("assets/meshes/Material.mesh"),
        ];
        // Material + Material2 are taken under materials/ (case-insensitively);
        // the meshes/ entry does not count. Mesh extension is ignored.
        assert_eq!(
            unique_asset_stem(&assets, "materials", "Material"),
            "Material3"
        );
    }

    #[test]
    fn unique_asset_stem_ignores_assets_in_nested_subfolders() {
        let assets = [asset_at("assets/meshes/sub/Cube.mesh")];
        // The nested asset is not an immediate child of meshes/, so Cube is free.
        assert_eq!(unique_asset_stem(&assets, "meshes", "Cube"), "Cube");
    }

    #[test]
    fn node_asset_stem_keeps_a_plain_node_name() {
        assert_eq!(node_asset_stem("Player"), "Player");
        // Inner spaces are preserved; only the surrounding whitespace is trimmed.
        assert_eq!(node_asset_stem("  Enemy Spawner  "), "Enemy Spawner");
    }

    #[test]
    fn node_asset_stem_strips_path_and_extension_separators() {
        // The writer treats `/`, `\\`, and `.` as path/extension separators, so they
        // are dropped from the default stem.
        assert_eq!(node_asset_stem("a/b\\c.d"), "abcd");
        assert_eq!(node_asset_stem("Level.01"), "Level01");
    }

    #[test]
    fn node_asset_stem_falls_back_when_nothing_usable_remains() {
        assert_eq!(node_asset_stem(""), "NodeAsset");
        assert_eq!(node_asset_stem("   "), "NodeAsset");
        // A name made entirely of stripped separators also falls back.
        assert_eq!(node_asset_stem("..//\\"), "NodeAsset");
    }

    #[test]
    fn parse_labels_trims_and_drops_empties() {
        assert_eq!(
            parse_labels(" hero ,  enemy,prop "),
            vec!["hero".to_string(), "enemy".to_string(), "prop".to_string()]
        );
        // Trailing/leading commas and whitespace-only entries never yield a blank
        // label; an all-empty input collapses to no labels (clears them).
        assert_eq!(
            parse_labels("a,,b, ,"),
            vec!["a".to_string(), "b".to_string()]
        );
        assert!(parse_labels("").is_empty());
        assert!(parse_labels("   ,  , ").is_empty());
    }

    #[test]
    fn unique_folder_name_skips_existing_sibling_folders() {
        let assets = [
            asset_at("assets/NewFolder/a.txt"),
            asset_at("assets/NewFolder2/b.txt"),
        ];
        assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder3");
    }

    #[test]
    fn unique_folder_name_scopes_to_parent_folder() {
        let assets = [
            asset_at("assets/textures/NewFolder/a.txt"),
            asset_at("assets/other/NewFolder/b.txt"),
        ];
        // Only textures/NewFolder counts under parent "textures"; the root-level
        // sibling NewFolder is free again under a different parent.
        assert_eq!(
            unique_folder_name(&assets, "textures", "NewFolder"),
            "NewFolder2"
        );
        assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder");
    }

    #[test]
    fn parse_live_route_recognizes_viewport_and_game_view_routes() {
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.Viewport.RenderFrame","arguments":{"width":320,"height":180}}"#
            ),
            Some(LiveRoute::RenderFrame {
                surface: LiveSurface::Viewport,
                width: Some(320),
                height: Some(180)
            })
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.RenderFrame","arguments":{"width":640}}"#
            ),
            Some(LiveRoute::RenderFrame {
                surface: LiveSurface::GameView,
                width: Some(640),
                height: None
            })
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"enter"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Enter))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"pause"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Pause))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"resume"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Resume))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"step"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Step))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"stop"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Stop))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"exit"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"restart"}}"#
            ),
            Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
        ));
        // `action` defaults to a read-only `state` query when omitted.
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play"}"#),
            Some(LiveRoute::GameViewPlay(PlayAction::State))
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.SendText","arguments":{"text":"Hero"}}"#
            ),
            Some(LiveRoute::GameViewSendText(text)) if text == "Hero"
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":["Enter","Space"]}}"#
            ),
            Some(LiveRoute::GameViewSendInput(Ok(keys)))
                if keys == vec!["Enter".to_string(), "Space".to_string()]
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":"Enter"}}"#
            ),
            Some(LiveRoute::GameViewSendInput(Ok(keys))) if keys == vec!["Enter".to_string()]
        ));
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":[1]}}"#
            ),
            Some(LiveRoute::GameViewSendInput(Err(_)))
        ));
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.Build.BuildScripts","command":true}"#),
            Some(LiveRoute::BuildScripts)
        ));
        assert!(parse_live_route(r#"{"api":"Acacia.Editor.Live.RenderFrame"}"#).is_none());
        assert!(parse_live_route(r#"{"api":"Acacia.Editor.Live.Play"}"#).is_none());
        // Generic host routes without visible-shell state still fall through to dispatch.
        assert!(parse_live_route(r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#).is_none());
        // Malformed input is not a live route either.
        assert!(parse_live_route("not json").is_none());
    }

    #[test]
    fn parse_live_route_recognizes_select_and_scrub() {
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.Live.SelectAsset","arguments":{"path":"assets/timelines/Intro.acaciadata"}}"#
            ),
            Some(LiveRoute::SelectAsset { path }) if path == "assets/timelines/Intro.acaciadata"
        ));
        // `t` (short) is accepted for the scrub time.
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"t":2.0}}"#),
            Some(LiveRoute::ScrubTimeline { time }) if (time - 2.0).abs() < 1e-6
        ));
        // `time` (long) is accepted too.
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"time":1.5}}"#
            ),
            Some(LiveRoute::ScrubTimeline { time }) if (time - 1.5).abs() < 1e-6
        ));
        // A bare scrub previews the start (t defaults to 0).
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.Live.ScrubTimeline"}"#),
            Some(LiveRoute::ScrubTimeline { time }) if time == 0.0
        ));
    }

    #[test]
    fn encode_png_produces_a_valid_png_and_rejects_size_mismatch() {
        // 2x2 opaque red.
        let rgba = [255u8, 0, 0, 255].repeat(4);
        let png = encode_png(&rgba, 2, 2).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // A buffer that does not match the claimed dimensions is rejected, not a panic.
        assert!(encode_png(&rgba, 4, 4).is_err());
    }

    #[test]
    fn viewport_surface_metrics_track_physical_pixels() {
        assert_eq!(
            ViewportSurfaceMetrics::from_logical(320.0, 180.0, 2.0).map(|metrics| metrics.size()),
            Some((640, 360))
        );
        assert_eq!(ViewportSurfaceMetrics::from_logical(0.5, 180.0, 2.0), None);
        assert_eq!(
            ViewportSurfaceMetrics::from_logical(5000.0, 5000.0, 2.0).map(|metrics| metrics.size()),
            Some((4096, 4096))
        );
    }

    #[test]
    fn panel_point_maps_to_buffer_pixels_on_hidpi() {
        // World viewport on a 2x display: the buffer tracks the panel size
        // (735x438 logical -> 1470x876 device), so the mapping is a pure
        // logical-to-device scale and the panel center hits the buffer center.
        let (x, y) = panel_point_to_buffer_px(735.0, 438.0, 2.0, 1470, 876, 367.5, 219.0);
        assert!((x - 735.0).abs() < 1.0e-3, "x was {x}");
        assert!((y - 438.0).abs() < 1.0e-3, "y was {y}");
    }

    #[test]
    fn panel_point_maps_through_contain_letterboxing() {
        // Play view forced to a 1920x1080 buffer inside an 800x600-logical
        // panel on a 2x display (1600x1200 device): contain-fit scales the
        // buffer by 1600/1920 and centers it, leaving 150-device-pixel bars
        // above and below. The panel center must map to the buffer center and
        // the top edge of the image to buffer y = 0.
        let (cx, cy) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 400.0, 300.0);
        assert!((cx - 960.0).abs() < 1.0e-3, "cx was {cx}");
        assert!((cy - 540.0).abs() < 1.0e-3, "cy was {cy}");
        let (ex, ey) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 0.0, 75.0);
        assert!(ex.abs() < 1.0e-3, "ex was {ex}");
        assert!(ey.abs() < 1.0e-3, "ey was {ey}");
    }

    #[test]
    fn game_view_profiles_cover_desktop_and_mobile_preview_shapes() {
        assert_eq!(
            game_view_profile_labels(),
            vec![
                "Free".to_string(),
                "16:9".to_string(),
                "4:3".to_string(),
                "960 x 448".to_string(),
                "Android Portrait".to_string(),
                "Android Landscape".to_string(),
                "iOS Portrait".to_string(),
                "iOS Landscape".to_string(),
            ]
        );
        assert_eq!(game_view_profile(0).unwrap().target.aspect(), 0.0);
        assert!((game_view_profile(1).unwrap().target.aspect() - 16.0 / 9.0).abs() < f32::EPSILON);
        assert!((game_view_profile(2).unwrap().target.aspect() - 4.0 / 3.0).abs() < f32::EPSILON);
        assert!(
            (game_view_profile(3).unwrap().target.aspect() - 960.0 / 448.0).abs() < f32::EPSILON
        );
        assert!((game_view_profile(4).unwrap().target.aspect() - 9.0 / 20.0).abs() < f32::EPSILON);
        assert!((game_view_profile(5).unwrap().target.aspect() - 20.0 / 9.0).abs() < f32::EPSILON);
        assert!((game_view_profile(6).unwrap().target.aspect() - 9.0 / 19.5).abs() < f32::EPSILON);
        assert!((game_view_profile(7).unwrap().target.aspect() - 19.5 / 9.0).abs() < f32::EPSILON);
        assert!(game_view_profile(-1).is_none());
        assert!(game_view_profile(8).is_none());
    }

    #[test]
    fn game_view_profiles_use_visible_render_surface() {
        let visible = Some(ViewportSurfaceMetrics {
            device_width: 1565,
            device_height: 880,
        });
        assert_eq!(
            game_view_render_metrics(visible, 0, 2.0).map(RenderBufferMetrics::size),
            Some((1565, 880))
        );
        assert_eq!(
            game_view_render_metrics(visible, 3, 2.0),
            Some(RenderBufferMetrics::new(960, 448, 1.0))
        );
        assert_eq!(game_view_render_metrics(None, 0, 2.0), None);
    }

    #[test]
    fn game_view_metrics_fall_back_to_viewport_surface_for_authoring_preview() {
        let fallback = Some(ViewportSurfaceMetrics {
            device_width: 1280,
            device_height: 960,
        });
        assert_eq!(
            game_view_render_metrics_with_fallback(None, fallback, 1, 1.0)
                .map(RenderBufferMetrics::size),
            Some((1280, 720))
        );
        assert_eq!(
            game_view_render_metrics_with_fallback(None, fallback, 3, 1.0),
            Some(RenderBufferMetrics::new(960, 448, 1.0))
        );
        assert_eq!(
            game_view_render_metrics_with_fallback(None, None, 1, 1.0),
            None
        );
    }

    #[test]
    fn play_step_gates_separate_running_from_paused() {
        // The timer steps only while the play session is actively running.
        assert!(play_should_step_state(PlaySessionState::Playing));
        assert!(!play_should_step_state(PlaySessionState::Paused));
        assert!(!play_should_step_state(PlaySessionState::Stopped));
        assert!(!play_should_step_state(PlaySessionState::Failed));

        // A single Step advances exactly from Paused, so it never races the
        // timer's own per-tick step.
        assert!(play_can_step_one_state(PlaySessionState::Paused));
        assert!(!play_can_step_one_state(PlaySessionState::Playing));
        assert!(!play_can_step_one_state(PlaySessionState::Stopped));
        assert!(!play_can_step_one_state(PlaySessionState::Failed));

        for state in [
            PlaySessionState::Stopped,
            PlaySessionState::Starting,
            PlaySessionState::Playing,
            PlaySessionState::Paused,
            PlaySessionState::Stepping,
            PlaySessionState::Stopping,
            PlaySessionState::Failed,
        ] {
            assert!(
                !(play_should_step_state(state) && play_can_step_one_state(state)),
                "clock-step and manual-step must not both be live ({state:?})"
            );
        }
    }

    #[test]
    fn viewport_consumes_play_snapshot_for_every_active_play_state() {
        for state in [
            PlaySessionState::Starting,
            PlaySessionState::Playing,
            PlaySessionState::Paused,
            PlaySessionState::Stepping,
            PlaySessionState::Stopping,
        ] {
            assert!(
                viewport_should_consume_play_snapshot(state),
                "Viewport must consume live play snapshots while {state:?}"
            );
        }

        assert!(!viewport_should_consume_play_snapshot(
            PlaySessionState::Stopped
        ));
        assert!(!viewport_should_consume_play_snapshot(
            PlaySessionState::Failed
        ));
    }

    #[test]
    fn play_session_state_drives_transport_lifecycle() {
        assert!(PlaySessionState::Stopped.can_enter());
        assert!(PlaySessionState::Failed.can_enter());
        assert!(!PlaySessionState::Playing.can_enter());

        assert!(!PlaySessionState::Stopped.can_stop());
        assert!(PlaySessionState::Starting.can_stop());
        assert!(PlaySessionState::Playing.can_stop());
        assert!(PlaySessionState::Paused.can_stop());
        assert!(PlaySessionState::Stepping.can_stop());
        assert!(PlaySessionState::Stopping.can_stop());
        assert!(!PlaySessionState::Failed.can_stop());

        assert_eq!(
            PlaySessionState::Playing.toggled_pause(),
            Some(PlaySessionState::Paused)
        );
        assert_eq!(
            PlaySessionState::Paused.toggled_pause(),
            Some(PlaySessionState::Playing)
        );
        assert_eq!(PlaySessionState::Stopped.toggled_pause(), None);

        assert!(play_should_step_state(PlaySessionState::Playing));
        assert!(!play_should_step_state(PlaySessionState::Paused));
        assert!(play_can_step_one_state(PlaySessionState::Paused));
        assert!(!play_can_step_one_state(PlaySessionState::Playing));
        assert_eq!(
            play_session_state_label(PlaySessionState::Stepping),
            "Stepping"
        );
    }

    #[test]
    fn play_chrome_state_exposes_exact_transport_capabilities() {
        let stopped = play_chrome_state(PlaySessionState::Stopped);
        assert_eq!(
            stopped,
            PlayChromeState {
                playing: false,
                paused: false,
                can_enter: true,
                can_stop: false,
                can_pause: false,
                can_step: false,
                label: "Stopped",
            }
        );

        let starting = play_chrome_state(PlaySessionState::Starting);
        assert!(starting.playing);
        assert!(starting.can_stop);
        assert!(!starting.can_enter);
        assert!(!starting.can_pause);
        assert!(!starting.can_step);
        assert_eq!(starting.label, "Starting");

        let playing = play_chrome_state(PlaySessionState::Playing);
        assert!(playing.playing);
        assert!(playing.can_stop);
        assert!(playing.can_pause);
        assert!(!playing.can_step);
        assert_eq!(playing.label, "Playing");

        let paused = play_chrome_state(PlaySessionState::Paused);
        assert!(paused.playing);
        assert!(paused.paused);
        assert!(paused.can_stop);
        assert!(paused.can_pause);
        assert!(paused.can_step);
        assert_eq!(paused.label, "Paused");

        let stepping = play_chrome_state(PlaySessionState::Stepping);
        assert!(stepping.playing);
        assert!(stepping.can_stop);
        assert!(!stepping.can_pause);
        assert!(!stepping.can_step);
        assert_eq!(stepping.label, "Stepping");

        let failed = play_chrome_state(PlaySessionState::Failed);
        assert!(!failed.playing);
        assert!(failed.can_enter);
        assert!(!failed.can_stop);
        assert!(!failed.can_pause);
        assert!(!failed.can_step);
        assert_eq!(failed.label, "Failed");
    }

    #[test]
    fn editor_surface_render_predicate_redraws_visible_live_frames() {
        assert!(
            editor_surface_should_render(false, true, 0, false, true),
            "a freshly stepped live frame must redraw a visible surface"
        );
        assert!(
            !editor_surface_should_render(false, true, 0, false, false),
            "an idle visible surface without requests should not redraw"
        );
        assert!(
            editor_surface_should_render(false, true, 1, false, false),
            "explicit frame requests still redraw"
        );
        assert!(
            editor_surface_should_render(false, true, 0, true, false),
            "resize redraws even without a live frame"
        );
        assert!(
            !editor_surface_should_render(false, false, 1, true, true),
            "hidden non-continuous surfaces stay idle"
        );
        assert!(
            editor_surface_should_render(true, false, 0, false, false),
            "continuous drivers such as profiler capture can render while hidden"
        );
        assert!(
            editor_surface_can_poll_pending_readback(false, false),
            "idle surfaces may reuse an already pending readback"
        );
        assert!(
            !editor_surface_can_poll_pending_readback(false, true),
            "a live frame must not be hidden behind stale pending readback"
        );
        assert!(
            !editor_surface_can_poll_pending_readback(true, false),
            "continuous drivers render fresh instead of polling stale readback"
        );
    }

    #[test]
    fn game_view_keyboard_bridge_separates_text_from_key_names() {
        assert_eq!(play_key_name("w").as_deref(), Some("W"));
        assert_eq!(play_key_name("7").as_deref(), Some("Alpha7"));
        assert_eq!(play_key_name("Return").as_deref(), Some("Enter"));
        assert_eq!(play_key_name("Hero"), None);

        assert_eq!(play_text_input("Hero").as_deref(), Some("Hero"));
        assert_eq!(play_text_input("w").as_deref(), Some("w"));
        assert_eq!(play_text_input(" ").as_deref(), Some(" "));
        assert_eq!(play_text_input("Return"), None);
        assert_eq!(play_text_input("\n"), None);
    }

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn active_after_selection_keeps_clicked_when_present() {
        assert_eq!(active_after_selection(&ids(&["a", "b"]), "a"), "a");
    }

    #[test]
    fn active_after_selection_promotes_survivor_when_clicked_removed() {
        // Ctrl-removing the active node promotes a remaining member so the
        // highlight set stays live.
        assert_eq!(active_after_selection(&ids(&["b", "c"]), "a"), "c");
    }

    #[test]
    fn active_after_selection_falls_back_to_clicked_when_set_emptied() {
        assert_eq!(active_after_selection(&[], "a"), "a");
    }

    #[test]
    fn compute_selection_plain_click_selects_single() {
        let visible = ids(&["a", "b", "c"]);
        let current = ids(&["a", "b"]);
        assert_eq!(
            compute_selection("c", false, false, "a", &current, &visible),
            ids(&["c"])
        );
    }

    #[test]
    fn compute_selection_ctrl_click_toggles_membership() {
        let visible = ids(&["a", "b", "c"]);
        // Add when absent.
        assert_eq!(
            compute_selection("c", true, false, "a", &ids(&["a"]), &visible),
            ids(&["a", "c"])
        );
        // Remove when present.
        assert_eq!(
            compute_selection("a", true, false, "a", &ids(&["a", "c"]), &visible),
            ids(&["c"])
        );
    }

    #[test]
    fn compute_selection_shift_click_selects_inclusive_range() {
        let visible = ids(&["a", "b", "c", "d"]);
        // Anchor before the clicked row.
        assert_eq!(
            compute_selection("c", false, true, "a", &[], &visible),
            ids(&["a", "b", "c"])
        );
        // Anchor after the clicked row (order-independent).
        assert_eq!(
            compute_selection("a", false, true, "c", &[], &visible),
            ids(&["a", "b", "c"])
        );
    }

    #[test]
    fn compute_selection_shift_without_anchor_falls_back_to_single() {
        let visible = ids(&["a", "b", "c"]);
        assert_eq!(
            compute_selection("b", false, true, "", &[], &visible),
            ids(&["b"])
        );
    }

    #[test]
    fn viewport_toggle_additive_adds_picked_when_absent() {
        let current = ids(&["a"]);
        assert_eq!(
            viewport_selection_toggle(Some("b"), &current, true),
            ids(&["a", "b"])
        );
    }

    #[test]
    fn viewport_toggle_additive_removes_picked_when_present() {
        let current = ids(&["a", "b"]);
        assert_eq!(
            viewport_selection_toggle(Some("a"), &current, true),
            ids(&["b"])
        );
    }

    #[test]
    fn viewport_toggle_plain_click_replaces_with_picked() {
        let current = ids(&["a", "b"]);
        assert_eq!(
            viewport_selection_toggle(Some("c"), &current, false),
            ids(&["c"])
        );
    }

    #[test]
    fn viewport_toggle_additive_empty_space_preserves_selection() {
        let current = ids(&["a", "b"]);
        assert_eq!(
            viewport_selection_toggle(None, &current, true),
            ids(&["a", "b"])
        );
    }

    #[test]
    fn viewport_toggle_plain_empty_space_preserves_selection() {
        // The handler short-circuits a plain empty-space click before calling the
        // helper, but the pure function still leaves the set untouched so it can
        // never clear on its own.
        let current = ids(&["a", "b"]);
        assert_eq!(
            viewport_selection_toggle(None, &current, false),
            ids(&["a", "b"])
        );
    }

    #[test]
    fn reparent_mark_status_uses_node_name_when_present() {
        assert_eq!(reparent_mark_status("Camera"), "Marked: Camera");
    }

    #[test]
    fn reparent_mark_status_falls_back_for_unnamed_node() {
        assert_eq!(reparent_mark_status(""), "Marked: (unnamed node)");
    }

    #[test]
    fn project_relative_path_rebases_paths_inside_the_project() {
        let root = PathBuf::from("/projects/samples/scaffold-project");
        let picked = root.join("assets/x.wav");
        assert_eq!(
            project_relative_path(&root, &picked),
            Some("assets/x.wav".to_string())
        );
    }

    #[test]
    fn project_relative_path_rejects_paths_outside_the_project() {
        let root = PathBuf::from("/projects/samples/scaffold-project");
        let picked = Path::new("/elsewhere/x.wav");
        assert_eq!(project_relative_path(&root, picked), None);
    }

    #[test]
    fn project_relative_path_joins_nested_subdirectories() {
        let root = PathBuf::from("/projects/samples/scaffold-project");
        let picked = root.join("assets/audio/sfx/jump.wav");
        assert_eq!(
            project_relative_path(&root, &picked),
            Some("assets/audio/sfx/jump.wav".to_string())
        );
    }

    #[test]
    fn world_open_argument_rebases_a_pick_inside_the_project() {
        let root = PathBuf::from("/projects/world-game");
        let picked = root.join("assets/worlds/level1.acacia");
        assert_eq!(
            world_open_argument(&root, &picked),
            Ok("assets/worlds/level1.acacia".to_string())
        );
    }

    #[test]
    fn world_open_argument_rejects_a_pick_outside_the_project() {
        let root = PathBuf::from("/projects/world-game");
        let picked = Path::new("/elsewhere/level1.acacia");
        let err = world_open_argument(&root, picked).unwrap_err();
        assert!(err.contains("outside the project"), "message: {err}");
    }

    #[test]
    fn save_world_as_filename_seed_uses_the_document_file_name() {
        assert_eq!(
            save_world_as_filename_seed(Some("assets/worlds/level1.acacia")),
            "level1.acacia"
        );
    }

    #[test]
    fn save_world_as_filename_seed_handles_a_bare_file_name() {
        assert_eq!(
            save_world_as_filename_seed(Some("world.acacia")),
            "world.acacia"
        );
    }

    #[test]
    fn save_world_as_filename_seed_falls_back_when_no_document_is_open() {
        assert_eq!(save_world_as_filename_seed(None), "untitled.acacia");
    }

    #[test]
    fn save_world_as_filename_seed_falls_back_on_a_trailing_separator() {
        // A path that ends in a slash has no file-name segment; the default name
        // keeps the dialog seeded instead of opening with an empty field.
        assert_eq!(
            save_world_as_filename_seed(Some("assets/worlds/")),
            "untitled.acacia"
        );
    }

    #[test]
    fn array_path_strips_only_a_trailing_index_suffix() {
        // Element rows arrive as "field[i]"; the bare array path drops the suffix.
        assert_eq!(array_path_from_field_key("waypoints[2]"), "waypoints");
        // Header rows already carry the bare name and pass through untouched.
        assert_eq!(array_path_from_field_key("waypoints"), "waypoints");
        // Only the trailing index is removed, so nested paths keep their indices.
        assert_eq!(
            array_path_from_field_key("path[0].points[3]"),
            "path[0].points"
        );
    }

    #[test]
    fn array_op_maps_insert_and_remove() {
        assert_eq!(
            component_array_op_from("insert", -1),
            Some(ComponentArrayOp::Insert)
        );
        // Insert ignores the index entirely (it always appends).
        assert_eq!(
            component_array_op_from("insert", 5),
            Some(ComponentArrayOp::Insert)
        );
        assert_eq!(
            component_array_op_from("remove", 2),
            Some(ComponentArrayOp::Remove(2))
        );
    }

    #[test]
    fn array_op_maps_moves_and_guards_top_of_list() {
        assert_eq!(
            component_array_op_from("move-up", 2),
            Some(ComponentArrayOp::Move { from: 2, to: 1 })
        );
        assert_eq!(
            component_array_op_from("move-down", 2),
            Some(ComponentArrayOp::Move { from: 2, to: 3 })
        );
        // Move-up at the top of the list is a no-op (the service guards the
        // bottom; the row count is not available to guard it in the wire).
        assert_eq!(component_array_op_from("move-up", 0), None);
    }

    #[test]
    fn array_op_rejects_unknown_op_and_negative_positional_index() {
        assert_eq!(component_array_op_from("shuffle", 0), None);
        assert_eq!(component_array_op_from("remove", -1), None);
        assert_eq!(component_array_op_from("move-down", -1), None);
    }

    /// The "open recent" handler short-circuits to "already open" when the picked
    /// entry resolves to the current project. The comparison canonicalizes both
    /// sides so a recents entry (stored canonical) matches a loaded root reported
    /// via a non-canonical (e.g. `.`-suffixed) path, and a different directory or
    /// a missing path is reported as not-current.
    #[test]
    fn project_path_matches_current_canonicalizes_and_distinguishes() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project = temp.path().join("project");
        let other = temp.path().join("other");
        std::fs::create_dir(&project).expect("create project dir");
        std::fs::create_dir(&other).expect("create other dir");

        // Same directory addressed two ways canonicalizes to a match.
        assert!(project_path_matches_current(&project.join("."), &project));
        // A different existing directory is not the current project.
        assert!(!project_path_matches_current(&other, &project));
        // A missing candidate falls back to a plain comparison: equal raw paths
        // still match, an unequal one does not.
        let missing = temp.path().join("missing");
        assert!(project_path_matches_current(&missing, &missing));
        assert!(!project_path_matches_current(&missing, &project));
    }

    /// The inspector's `on_edit_asset_field` handler routes an asset-target edit
    /// to `EditorService::set_asset_field` with the row's raw `field_key` and the
    /// committed value. This exercises that exact call against a real material
    /// project the way the wired handler does: it must rewrite the source file,
    /// succeed, and return the World/Assets/Inspector/Console/History refresh
    /// hints the apply path relies on.
    #[test]
    fn edit_asset_field_dispatch_rewrites_material_and_refreshes_surfaces() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project_dir = temp.path().join("dispatch-project");
        let (mut service, _info) = EditorService::create_project(
            &project_dir,
            acacia_editor::project::ProjectTemplate::Default,
        )
        .expect("create project");
        let (create_result, material_id) = service.create_material("Metal", [1.0, 1.0, 1.0, 1.0]);
        assert!(create_result.is_success(), "material create should succeed");
        let asset_id = material_id.expect("created material id");

        // The shell sets the asset as the inspector target before any field edit;
        // mirror that so the dispatch context matches the live handler.
        let select = service.select_asset(&asset_id);
        assert!(select.is_success(), "asset selection should succeed");

        // This is the precise call `on_edit_asset_field` makes: the raw TOML key
        // (`base_color`, no "Material" prefix) and the committed value.
        let result = service.set_asset_field(&asset_id, "base_color", "1, 0, 0, 1");
        assert!(
            result.is_success(),
            "asset-field dispatch should succeed: {}",
            result.message
        );
        assert!(
            result.refresh_hints.contains(&EditorRefreshHint::World)
                && result.refresh_hints.contains(&EditorRefreshHint::Assets)
                && result.refresh_hints.contains(&EditorRefreshHint::Inspector)
                && result.refresh_hints.contains(&EditorRefreshHint::Console)
                && result.refresh_hints.contains(&EditorRefreshHint::History),
            "asset-field dispatch should request every surface the apply path refreshes: {:?}",
            result.refresh_hints
        );

        // The edited key reaches the on-disk material source verbatim.
        let source_rel = service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == asset_id)
            .map(|asset| asset.path)
            .expect("material asset in snapshot");
        let source = std::fs::read_to_string(project_dir.join(source_rel))
            .expect("read material source file");
        assert!(
            source.contains("base_color = [1.0, 0.0, 0.0, 1.0]"),
            "edited base_color should be written to the material source: {source}"
        );

        // An unknown key is rejected to the console without panicking, matching the
        // handler's reliance on the service to validate rather than the shell.
        let rejected = service.set_asset_field(&asset_id, "not_a_material_field", "1");
        assert!(
            !rejected.is_success(),
            "unknown asset field should be rejected, not applied"
        );
    }

    /// The Window-menu `on_select_project_settings` handler and the inspector's
    /// `on_edit_project_setting` handler dispatch to
    /// `EditorService::select_project_settings` / `set_project_setting`, with the
    /// shell's real injected provider categories. This walks that exact path:
    /// the shell injects `project_settings_categories`, selects the
    /// project-settings target (so the inspector renders one section per
    /// category), then commits a physics-gravity edit through the qualified
    /// field-key the inspector row carries verbatim. The edit must succeed,
    /// refresh the inspector, and reach the on-disk physics settings file — the
    /// flow the user drives by hand (open Project Settings, edit gravity, check
    /// `ProjectSettings/physics.acaciadata`).
    #[test]
    fn project_settings_dispatch_selects_and_rewrites_physics_gravity() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project_dir = temp.path().join("settings-project");
        let (service, _info) = EditorService::create_project(
            &project_dir,
            acacia_editor::project::ProjectTemplate::Default,
        )
        .expect("create project");
        // Exactly what `build_host` injects: the production provider categories.
        let mut service = service.with_settings_categories(project_settings_categories());

        // `on_select_project_settings` switches the inspector to the settings
        // target; the sections it renders are the injected categories, so Physics
        // (a shell-linked provider) must be present.
        let select = service.select_project_settings();
        assert!(
            select.is_success(),
            "select project settings should succeed"
        );
        let snapshot = service.snapshot();
        assert_eq!(snapshot.inspector_target_type, "project-settings");
        assert!(
            snapshot
                .inspector_sections
                .iter()
                .any(|section| section.title == "Physics"),
            "the injected Physics category should render a settings section: {:?}",
            snapshot
                .inspector_sections
                .iter()
                .map(|section| section.title.clone())
                .collect::<Vec<_>>()
        );
        // Input is a newly-linked provider whose schema has fields, so its
        // category must also render a section (Navigation's schema is empty, so
        // it intentionally renders none and is not asserted here).
        assert!(
            snapshot
                .inspector_sections
                .iter()
                .any(|section| section.title == "Input"),
            "the injected Input category should render a settings section: {:?}",
            snapshot
                .inspector_sections
                .iter()
                .map(|section| section.title.clone())
                .collect::<Vec<_>>()
        );

        // The precise call `on_edit_project_setting` makes: the category-qualified
        // field key the inspector row carries (`physics/gravity`) and the committed
        // value. Gravity is a Vec3 row, committed as a comma-separated triple.
        let result = service.set_project_setting("physics/gravity", "0, -20, 0");
        assert!(
            result.is_success(),
            "project-setting dispatch should succeed: {}",
            result.message
        );
        assert!(
            result.refresh_hints.contains(&EditorRefreshHint::Inspector)
                && result.refresh_hints.contains(&EditorRefreshHint::Console)
                && result.refresh_hints.contains(&EditorRefreshHint::History),
            "project-setting dispatch should request the surfaces the apply path refreshes: {:?}",
            result.refresh_hints
        );

        // The edit lands in the provider's settings file, creating it if the fresh
        // project did not scaffold one.
        let settings_path = project_dir
            .join("ProjectSettings")
            .join("physics.acaciadata");
        let source = std::fs::read_to_string(&settings_path)
            .expect("physics settings file should exist after the edit");
        assert!(
            source.contains("gravity"),
            "edited gravity should be written to the physics settings file: {source}"
        );

        // An unknown qualified key is rejected without mutating, matching the
        // handler's reliance on the service to validate.
        let rejected = service.set_project_setting("physics/not_a_field", "1");
        assert!(
            !rejected.is_success(),
            "unknown project-setting field should be rejected, not applied"
        );
    }

    /// `note_settings_apply_on_next_play` is the "applies on next play" surface:
    /// it must drop a console hint after a *successful* settings edit while a play
    /// session is active, and stay silent otherwise (not playing, or a failed /
    /// no-op edit). Mirrors what the `on_edit_project_setting` wire does after the
    /// service write.
    #[test]
    fn settings_edit_while_playing_hints_applies_on_next_play() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project_dir = temp.path().join("hint-project");
        let (service, _info) = EditorService::create_project(
            &project_dir,
            acacia_editor::project::ProjectTemplate::Default,
        )
        .expect("create project");
        let mut service = service.with_settings_categories(project_settings_categories());

        let hint = "Settings change applies on next play.";
        let console_has_hint = |service: &EditorService| {
            service
                .snapshot()
                .console_entries
                .iter()
                .any(|entry| entry.message == hint)
        };

        // Not playing: a successful edit drops no hint.
        let edit = service.set_project_setting("physics/gravity", "0, -20, 0");
        note_settings_apply_on_next_play(&mut service, &edit, false);
        assert!(
            !console_has_hint(&service),
            "no hint should appear when nothing is playing"
        );

        // Playing + successful edit: the hint is surfaced.
        let edit = service.set_project_setting("physics/gravity", "0, -15, 0");
        assert!(edit.is_success());
        note_settings_apply_on_next_play(&mut service, &edit, true);
        assert!(
            console_has_hint(&service),
            "a successful edit while playing should hint that it applies next play"
        );

        // Playing but the edit failed: no hint (the change never landed).
        let failed = EditorCommandResult::failed(
            "bad",
            "settings",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Console],
        );
        let before = service.snapshot().console_entries.len();
        note_settings_apply_on_next_play(&mut service, &failed, true);
        assert_eq!(
            service.snapshot().console_entries.len(),
            before,
            "a failed edit must not emit the apply-on-next-play hint"
        );
    }

    /// Pull the `kebab-case` callback names a Slint MenuBar block fires. Matches
    /// `EditorBridge.<name>(` (a callback invocation) but skips `EditorBridge.<x> =`
    /// property writes (e.g. the Rename item's `renaming-node-id = …`), which are
    /// covered by the snapshot/view-state mirror, not the action forwarders.
    fn menu_callbacks(menubar_src: &str) -> std::collections::BTreeSet<String> {
        let mut names = std::collections::BTreeSet::new();
        let mut rest = menubar_src;
        while let Some(pos) = rest.find("EditorBridge.") {
            rest = &rest[pos + "EditorBridge.".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            let after = &rest[name.len()..];
            // A callback invocation is followed by `(`; a property write by ` =`.
            if after.trim_start().starts_with('(') {
                names.insert(name);
            }
        }
        names
    }

    /// Slice the verbatim MenuBar block out of `dock/region.slint` (the floating
    /// window's copy). The block spans the first `MenuBar {` to the PanelBody
    /// comment that follows it; parsing the source rather than the live component
    /// keeps the test backend-free.
    fn floating_menubar_block(region_src: &str) -> &str {
        let start = region_src
            .find("MenuBar {")
            .expect("FloatingPanelWindow must declare a MenuBar");
        let tail = &region_src[start..];
        let end = tail
            .find("// Absolute geometry, mirroring DockLeaf")
            .expect("MenuBar block must precede the PanelBody geometry comment");
        &tail[..end]
    }

    /// Slice the `wire_floating_action_forwarders` body out of its owner module.
    fn forwarder_block(forwarder_src: &str) -> &str {
        let start = forwarder_src
            .find("fn wire_floating_action_forwarders")
            .expect("forwarder fn must exist");
        &forwarder_src[start..]
    }

    /// Every callback the floating window's MenuBar fires must have a matching
    /// `on_<name>` forwarder in `wire_floating_action_forwarders`, or activating
    /// that menu item from a floated window is a silent no-op (the floating
    /// bridge's callback is unconnected). This is the exact bug class behind the
    /// originally-inert Edit > Project Settings entry; the source-level guard
    /// fails the build if a future MenuBar item is added without its forwarder.
    #[test]
    fn floating_menu_callbacks_are_all_forwarded() {
        let region_src = include_str!("../ui/dock/region.slint");
        let forwarder_src = include_str!("app/floating_forwarders.rs");
        let menubar = floating_menubar_block(region_src);
        let forwarders = forwarder_block(forwarder_src);

        let fired = menu_callbacks(menubar);
        assert!(
            fired.contains("enter-play")
                && fired.contains("select-project-settings")
                && fired.contains("toggle-panel"),
            "sanity: parsed MenuBar should fire the known Edit/Window callbacks: {fired:?}"
        );

        let missing: Vec<&String> = fired
            .iter()
            .filter(|name| {
                let on_ident = format!("on_{}", name.replace('-', "_"));
                !forwarders.contains(&on_ident)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "floating MenuBar fires callbacks with no forwarder in \
             wire_floating_action_forwarders (their menu items are inert on a \
             floated window): {missing:?}"
        );
    }

    /// The Window menu iterates `EditorBridge.window-menu`; a freshly floated
    /// window must receive that model or its Window menu shows only the static
    /// "Reset Layout". The dock keeps the menu in one persistent `Rc<VecModel>`
    /// that `push_models` mutates in place, and `bind_menu_models` hands the
    /// floating bridge that same `ModelRc`, so the menu stays live. Assert the
    /// `dock/region.slint` Window menu still drives off `window-menu` (the model
    /// `bind_menu_models` shares) so the share target cannot silently drift.
    #[test]
    fn floating_window_menu_iterates_the_shared_model() {
        let region_src = include_str!("../ui/dock/region.slint");
        let menubar = floating_menubar_block(region_src);
        assert!(
            menubar.contains("for entry in EditorBridge.window-menu"),
            "floating Window menu must iterate the shared window-menu model that \
             bind_menu_models hands to the floating bridge"
        );
        assert!(
            menubar.contains("for entry in EditorBridge.recent-project-rows"),
            "floating Open Recent menu must iterate the recent-project-rows model \
             that bind_menu_models / refresh_recent_project_rows seed and re-mirror"
        );
    }

    /// The "New Data Asset" submenu's type list is dynamic: it iterates the
    /// `data-asset-types` model the sink populates from the snapshot, and gates an
    /// empty list to a disabled Build-Scripts hint. Assert both the main and the
    /// floating MenuBars drive off that model so the verbatim-duplicate menus stay
    /// in sync (and a freshly built schema reaches the picker without a reload).
    /// Also assert the assets panel's browser-ctx ContextMenuArea iterates the same
    /// model so the right-click "New <Type>" items stay in sync with the MenuBar.
    #[test]
    fn new_data_asset_menu_iterates_the_dynamic_type_list() {
        let main_src = include_str!("../ui/main.slint");
        let region_src = include_str!("../ui/dock/region.slint");
        let assets_src = include_str!("../ui/panels/assets.slint");
        for (name, src) in [
            ("main.slint", main_src),
            ("region.slint", region_src),
            ("assets.slint", assets_src),
        ] {
            assert!(
                src.contains("for type-name in EditorBridge.data-asset-types: MenuItem"),
                "{name} New Data Asset menu must iterate the data-asset-types model"
            );
            assert!(
                src.contains("EditorBridge.create-data-asset(type-name)"),
                "{name} New Data Asset items must fire create-data-asset with the type"
            );
            assert!(
                src.contains("if EditorBridge.data-asset-types.length == 0"),
                "{name} New Data Asset menu must gate an empty schema to a hint item"
            );
        }
    }

    /// INVARIANT: assets panel actions live on NATIVE right-click context menus,
    /// not the old `AssetBrowserActionsButton` / `AssetActionsButton` ellipsis
    /// buttons and the hand-rolled PopupWindow menus. Two panel-level
    /// ContextMenuAreas replace them: `browser-ctx` for the panel background
    /// (creation / import / view actions) and `item-ctx` for individual asset
    /// items (open / reveal / instantiate / reimport / move / delete). Both
    /// have `enabled: false` so the auto-trigger is dead; `browser-ctx` is
    /// shown from a background TouchArea and `item-ctx` is shown from the
    /// tile/row TouchAreas after selecting the asset.
    #[test]
    fn asset_actions_use_native_context_menus() {
        let assets_src = include_str!("../ui/panels/assets.slint");
        // Tombstone: the ellipsis button components and the PopupWindow menus
        // (plus their detached anchors) are gone.
        assert!(
            !assets_src.contains("AssetBrowserActionsButton"),
            "the AssetBrowserActionsButton ellipsis component must be removed from assets.slint"
        );
        assert!(
            !assets_src.contains("AssetActionsButton"),
            "the AssetActionsButton ellipsis component must be removed from assets.slint"
        );
        assert!(
            !assets_src.contains("browser-menu"),
            "the hand-rolled browser-menu PopupWindow must be removed from assets.slint"
        );
        assert!(
            !assets_src.contains("asset-item-menu"),
            "the hand-rolled asset-item-menu PopupWindow (and its anchor) must be removed"
        );

        // Presence: browser-ctx and item-ctx ContextMenuAreas, both with auto-
        // trigger disabled.
        assert_eq!(
            assets_src
                .matches("browser-ctx := ContextMenuArea {")
                .count(),
            1,
            "assets panel must have one browser-ctx ContextMenuArea for panel-background right-click"
        );
        assert_eq!(
            assets_src.matches("item-ctx := ContextMenuArea {").count(),
            1,
            "assets panel must have one item-ctx ContextMenuArea for per-asset right-click"
        );
        // Both ContextMenuAreas have enabled: false so the auto-trigger is dead.
        assert!(
            assets_src.matches("enabled: false;").count() >= 2,
            "both ContextMenuAreas must have enabled: false so the auto-trigger is dead"
        );

        // browser-ctx carries all creation, import, and view-toggle actions.
        for title in [
            "New Folder",
            "New Material",
            "New Animation Clip",
            "New UI Document",
            "New Script",
            "New Cube",
            "New Sphere",
            "New Plane",
            "New Capsule",
            "Import Asset",
            "Refresh Database",
            "Reimport Stale Assets",
            "Thumbnail Grid",
            "Dense List",
        ] {
            assert!(
                assets_src.contains(&format!("title: \"{title}\";")),
                "browser-ctx must carry the `{title}` action as a MenuItem title"
            );
        }

        // item-ctx carries all per-asset actions.
        for title in [
            "Open",
            "Reveal in Finder",
            "Instantiate",
            "Reimport",
            "Move",
            "Delete",
        ] {
            assert!(
                assets_src.contains(&format!("title: \"{title}\";")),
                "item-ctx must carry the `{title}` action as a MenuItem title"
            );
        }

        // View-toggle items keep their enabled gates from the popup (so only the
        // inactive mode is offered as a clickable option).
        assert!(
            assets_src.contains("enabled: EditorBridge.assets-list-view;"),
            "Thumbnail Grid must be enabled only when list view is active (switching away from it)"
        );
        assert!(
            assets_src.contains("enabled: !EditorBridge.assets-list-view;"),
            "Dense List must be enabled only when grid view is active (switching away from it)"
        );

        // The Instantiate item keeps its kind gate, now on the canonical "Node"
        // kind (unified with the registry/importer type name).
        assert!(
            assets_src.contains("enabled: EditorBridge.selected-asset-kind == \"Node\";"),
            "Instantiate must stay gated on selected-asset-kind == Node"
        );

        for (title, condition) in [
            ("New Material", "EditorBridge.can-create-material"),
            (
                "New Animation Clip",
                "EditorBridge.can-create-animation-clip",
            ),
            ("New Timeline", "EditorBridge.can-create-timeline"),
            ("New UI Document", "EditorBridge.can-create-ui-document"),
            ("New Cube", "EditorBridge.can-create-primitive-mesh"),
            ("New Sphere", "EditorBridge.can-create-primitive-mesh"),
            ("New Plane", "EditorBridge.can-create-primitive-mesh"),
            ("New Capsule", "EditorBridge.can-create-primitive-mesh"),
        ] {
            assert!(
                item_has_presence_condition(assets_src, title, condition),
                "assets panel native context menu `{title}` must be absent unless `{condition}` is true"
            );
        }

        // The tile/row right-click branches select the asset BEFORE showing the
        // menu (items act on the selection and the native menu blocks
        // synchronously). Check the ordering via the first occurrence of the
        // right-button branch pattern.
        let down_pos = assets_src
            .find("event.button == PointerEventButton.right")
            .expect("tile/row TouchAreas must add a right-button branch");
        let branch = &assets_src[down_pos..];
        let select_pos = branch
            .find("EditorBridge.select-asset(tile.id);")
            .expect("the right-click branch must select the asset before show()");
        let show_pos = branch
            .find("item-ctx.show(")
            .expect("the right-click branch must show item-ctx");
        assert!(
            select_pos < show_pos,
            "the right-click branch must select the asset BEFORE item-ctx.show() so the \
             synchronously-blocking native menu's items act on the freshly-selected asset"
        );
        // The overlay tooltip is cleared so it does not linger over the native menu.
        assert!(
            branch[..show_pos].contains("EditorBridge.tooltip-text = \"\";"),
            "the right-click branch must clear the overlay tooltip before item-ctx.show()"
        );
    }

    /// INVARIANT: inspector component section actions live on a NATIVE right-click
    /// context menu on the section header, not the old per-section "..." ellipsis
    /// button (`ComponentActionMenuButton`) and its hand-rolled `component-menu`
    /// PopupWindow. The `ComponentActionMenuButton` component and the `component-menu`
    /// PopupWindow are gone; a `ContextMenuArea` (`comp-ctx`) inside each `SectionHeader`
    /// hosts a `Menu` with the same Reset Component / Remove Component / Remove Script
    /// actions, shown programmatically from a right-button-down branch on the section
    /// header. Only removable node-target sections (non-multi-node selection) expose the
    /// menu — matching the old button's visibility condition. `enabled: false` kills the
    /// auto-trigger; `show()` is the last statement of the right-click branch so the
    /// synchronously-blocking native NSMenu sees the correct state.
    #[test]
    fn component_actions_use_native_context_menu() {
        let inspector_src = include_str!("../ui/panels/inspector.slint");

        // Tombstone: the ellipsis button component and the component-menu PopupWindow
        // are gone from inspector.slint.
        assert!(
            !inspector_src.contains("ComponentActionMenuButton"),
            "the per-section ellipsis ComponentActionMenuButton must be removed from inspector.slint"
        );
        assert!(
            !inspector_src.contains("component-menu"),
            "the hand-rolled component-menu PopupWindow must be removed from inspector.slint"
        );

        // Presence: a comp-ctx ContextMenuArea with auto-trigger disabled. It lives
        // inside SectionHeader so every section row gets its own instance.
        assert!(
            inspector_src.contains("comp-ctx := ContextMenuArea {"),
            "SectionHeader must contain a comp-ctx ContextMenuArea for right-click actions"
        );
        assert!(
            inspector_src.contains("enabled: false;"),
            "the comp-ctx ContextMenuArea auto-trigger must be disabled; the TouchArea shows it via show()"
        );

        // The Menu carries all three action titles (Reset Component and Remove Component
        // for regular sections, Remove Script for script sections). Enabled gates switch
        // availability based on root.item.script so both axes are always present in the
        // menu but only the appropriate items are enabled.
        for title in ["Reset Component", "Remove Component", "Remove Script"] {
            assert!(
                inspector_src.contains(&format!("title: \"{title}\";")),
                "comp-ctx must carry the `{title}` action as a MenuItem title"
            );
        }

        // Reset Component and Remove Component are enabled only for non-script sections.
        assert!(
            inspector_src.contains("enabled: !root.item.script;"),
            "Reset Component and Remove Component must be gated on !root.item.script"
        );
        // Remove Script is enabled only for script sections.
        assert!(
            inspector_src.contains("enabled: root.item.script;"),
            "Remove Script must be gated on root.item.script"
        );

        // Each item fires the same callback the popup row fired.
        for call in [
            "EditorBridge.reset-component(root.item.component);",
            "EditorBridge.remove-component(root.item.component);",
            "EditorBridge.detach-script(root.item.component);",
        ] {
            assert!(
                inspector_src.contains(call),
                "comp-ctx must keep firing `{call}`"
            );
        }

        // The section title TouchArea toggles fold on left click for every
        // section. The right-click menu branch is still gated on the same
        // condition the old button used (node-target, is-removable, not
        // multi-node-selection).
        assert!(
            inspector_src.contains("EditorBridge.toggle-section-fold(root.item.field-key);"),
            "the section title TouchArea must toggle inspector section fold state"
        );
        for token in [
            "root.node-target",
            "root.item.is-removable",
            "!root.multi-node-target",
            "event.button == PointerEventButton.right",
        ] {
            assert!(
                inspector_src.contains(token),
                "the right-click branch must keep `{token}`"
            );
        }

        let touch_pos = inspector_src
            .find("TouchArea {\n        x: root.title-x;")
            .expect("SectionHeader title TouchArea must start at title-x");
        let branch_pos = inspector_src[touch_pos..]
            .find("event.button == PointerEventButton.right")
            .expect("SectionHeader title TouchArea must contain the right-click branch");
        let title_left_branch = &inspector_src[touch_pos..touch_pos + branch_pos];
        for token in [
            "event.button == PointerEventButton.left",
            "event.kind == PointerEventKind.up",
            "EditorBridge.toggle-section-fold(root.item.field-key);",
        ] {
            assert!(
                title_left_branch.contains(token),
                "the title TouchArea left-click branch must contain `{token}`"
            );
        }

        // The tooltip is cleared before show() (ordering guard).
        let down_pos = inspector_src
            .find("event.button == PointerEventButton.right")
            .expect("SectionHeader must add a right-button branch on the TouchArea");
        let branch = &inspector_src[down_pos..];
        let show_pos = branch
            .find("comp-ctx.show(")
            .expect("the right-click branch must show comp-ctx");
        assert!(
            branch[..show_pos].contains("EditorBridge.tooltip-text = \"\";"),
            "the right-click branch must clear the overlay tooltip before comp-ctx.show()"
        );
    }

    /// INVARIANT: every popup that hosts a search FlatField must park focus on the
    /// host window's root scope (`EditorBridge.focus-window-root()`) before
    /// `show()`. Slint's PopupWindow has no `closed` callback, so a popup closed by
    /// click-outside or Escape cannot run a teardown hook; instead Slint restores
    /// focus to whatever the parent window held when the popup opened. Parking the
    /// root scope there means EVERY close path restores focus to the root, whose
    /// `changed has-focus` clears `text-input-focused` and unwedges the window.
    /// Drop the call from a search popup and a row-chosen close would clear focus
    /// fine, but Escape / click-outside would latch the gate and wedge focus.
    #[test]
    fn popup_search_fields_park_root_focus_before_show() {
        let inspector_src = include_str!("../ui/panels/inspector.slint");

        // Each search popup's `.show()` call: the enclosing handler — from the
        // `=> {` that opens it back to the `.show()` — must park root focus first.
        let show_calls = [
            ("reference picker", "picker.show();"),
            ("component picker", "component-picker.show();"),
        ];
        for (label, show_call) in show_calls {
            let show_pos = inspector_src
                .find(show_call)
                .unwrap_or_else(|| panic!("{label}: `{show_call}` not found"));
            // The handler body is everything between the `=> {` that opens this
            // handler (the last one before the show call) and the show call.
            let handler_start = inspector_src[..show_pos]
                .rfind("=> {")
                .unwrap_or_else(|| panic!("{label}: no enclosing handler before `{show_call}`"));
            let handler = &inspector_src[handler_start..show_pos];
            assert!(
                handler.contains("EditorBridge.focus-window-root()"),
                "{label} must call EditorBridge.focus-window-root() before {show_call} \
                 so the popup's search field unwedges focus on every close path"
            );
        }
    }

    /// INVARIANT: every refresh funnel that can swap the inspector to a different
    /// target must call `park_text_focus_before_target_change` before its sinks
    /// run. Same-length inspector refreshes reuse the row delegates in place (so
    /// a focused field survives the swap with its typed text and `user-edited`
    /// flag), wedging the shared `text-input-focused` gate and leaving a phantom
    /// caret in whatever row lands at that position (live-found on browser-quest:
    /// an asset's "axe" kind string offered to a node's Sort Layer). The park
    /// blurs the field at the swap and re-arms the shortcut roots. It does NOT by
    /// itself decide where the in-flight edit goes — `changed has-focus` runs
    /// deferred, after the sinks — which is why the blur commit is additionally
    /// identity-stamped (see `blur_commits_are_identity_stamped`).
    #[test]
    fn refresh_funnels_park_text_focus_before_target_swaps() {
        let surface_sync_src = include_str!("app/surface_sync.rs");
        let fn_body = |name: &str| {
            let start = surface_sync_src
                .find(name)
                .unwrap_or_else(|| panic!("`{name}` not found in app/surface_sync.rs"));
            let len = surface_sync_src[start..]
                .find("\n}\n")
                .unwrap_or_else(|| panic!("`{name}`: no top-level closing brace"));
            &surface_sync_src[start..start + len]
        };
        for funnel in ["fn sync_all_surfaces(", "fn sync_hints_surfaces("] {
            let body = fn_body(funnel);
            let park_pos = body.find("park_text_focus_before_target_change(window, snapshot)");
            let sink_pos = body.find("THUMBS.with");
            match (park_pos, sink_pos) {
                (Some(park), Some(sink)) => assert!(
                    park < sink,
                    "{funnel} must park text focus BEFORE its sinks swap the rows"
                ),
                _ => panic!(
                    "{funnel} must call park_text_focus_before_target_change(window, snapshot) \
                     ahead of its THUMBS sink sync"
                ),
            }
        }
        // The park itself: gate on the shared focus flag, fire only when the
        // target identity (id or type) actually changes, and give every window's
        // root scope its focus so the owning window's field blurs.
        let park = fn_body("fn park_text_focus_before_target_change(");
        for needle in [
            "get_text_input_focused()",
            "get_inspector_target_id()",
            "get_inspector_target_type()",
            "window.invoke_give_root_focus()",
            "floating.invoke_give_root_focus()",
        ] {
            assert!(
                park.contains(needle),
                "park_text_focus_before_target_change must use `{needle}`"
            );
        }
    }

    /// INVARIANT: blur commits must be identity-guarded. `changed has-focus` runs
    /// deferred in the event loop, so by the time a parked field's blur callback
    /// fires, the sinks have already swapped the bridge target and the reused row
    /// delegates under it — every live property names the NEW target. The only
    /// state from typing time is what the field captured synchronously in its
    /// `edited` handler: `typed-stamp`. A blur commit whose live `commit-stamp`
    /// no longer matches that capture is dropped (live-found on browser-quest:
    /// with axe.power equal to bluesword.power, an in-flight axe edit landed in
    /// bluesword — the equal value suppressed the `changed text` re-seed that
    /// otherwise masks the race).
    #[test]
    fn blur_commits_are_identity_stamped() {
        let widgets_src = include_str!("../ui/widgets.slint");
        let inspector_src = include_str!("../ui/panels/inspector.slint");
        let assets_src = include_str!("../ui/panels/assets.slint");
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");

        // Both text widgets capture the stamp at typing time and gate the blur
        // commit on it still matching.
        for (label, src) in [("FlatField", widgets_src), ("ChannelField", inspector_src)] {
            assert!(
                src.contains("root.typed-stamp = root.commit-stamp"),
                "{label} must capture commit-stamp synchronously in `edited`"
            );
            assert!(
                src.contains("root.typed-stamp == root.commit-stamp"),
                "{label} must gate its blur commit on the captured stamp"
            );
        }

        // Every inspector value row binds the shared row identity; the header
        // rename, assets selection strip, and hierarchy inline rename bind the
        // identity their commit handlers resolve at commit time.
        assert!(
            inspector_src.contains("property <string> row-stamp"),
            "FieldEditorRow must define the shared row identity stamp"
        );
        assert!(
            inspector_src
                .matches("commit-stamp: root.row-stamp;")
                .count()
                >= 15,
            "every FieldEditorRow text/channel/color widget must bind commit-stamp \
             (1 text + 13 channels + 1 color)"
        );
        assert!(
            inspector_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
            "the inspector header rename field must stamp the inspector target"
        );
        assert_eq!(
            assets_src
                .matches("commit-stamp: EditorBridge.selected-asset-path;")
                .count(),
            2,
            "the assets selection strip name+labels fields must stamp the selected asset"
        );
        assert!(
            hierarchy_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
            "the hierarchy inline-rename field must stamp the rename target"
        );
    }

    /// INVARIANT: hierarchy rows carry NO per-row active toggle. The row used to
    /// host a `MonoCheck` wired to `set-node-active`, but its only feedback was a
    /// 2px dot plus name dimming, so beside the decorative marker square it read as
    /// a second, broken square. It was removed; enable/disable now lives solely on
    /// the inspector header checkbox (the same undoable `set-node-active` path), so
    /// this asserts the row drops the widget while the inspector keeps the feature.
    #[test]
    fn hierarchy_rows_have_no_active_toggle() {
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");
        let inspector_src = include_str!("../ui/panels/inspector.slint");

        // No per-row toggle: the row neither instantiates a MonoCheck nor wires the
        // node-active callback from a row delegate.
        assert!(
            !hierarchy_src.contains("MonoCheck"),
            "hierarchy rows must not host a per-row active-toggle MonoCheck"
        );
        assert!(
            !hierarchy_src.contains("set-node-active"),
            "the hierarchy row must not wire set-node-active; enable/disable lives \
             on the inspector header"
        );

        // The decorative marker square stays.
        assert!(
            hierarchy_src.contains("width: 8px;") && hierarchy_src.contains("height: 8px;"),
            "the decorative 8x8 node-marker square must remain on the row"
        );

        // Enable/disable is not lost: the inspector header checkbox still drives the
        // same undoable set-node-active path.
        assert!(
            inspector_src
                .contains("EditorBridge.set-node-active(EditorBridge.inspector-target-id, value)"),
            "the inspector header checkbox must keep driving set-node-active so node \
             enable/disable survives removing the row toggle"
        );
    }

    /// The editor has one live-world hierarchy and one asset-local structure
    /// surface. Asset Structure owns opened Node assets, UI documents, and CSS
    /// stylesheets, so the old split Node/UI hierarchy panel ids must not return.
    #[test]
    fn authoring_hierarchies_use_world_and_asset_structure_surfaces() {
        let registry_src = include_str!("dock/registry.rs");
        let region_src = include_str!("../ui/dock/region.slint");
        let bridge_src = include_str!("../ui/bridge.slint");
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");
        let main_ui_src = include_str!("../ui/main.slint");
        let sinks_src = include_str!("dock/sinks.rs");

        for (id, title, component, rows) in [
            (
                "world-hierarchy",
                "World Hierarchy",
                "WorldHierarchyPanel",
                "world-hierarchy-rows",
            ),
            (
                "asset-structure",
                "Asset Structure",
                "AssetStructurePanel",
                "asset-structure-rows",
            ),
        ] {
            assert!(
                registry_src.contains(&format!("title: \"{title}\"")),
                "dock registry must expose the `{title}` title"
            );
            assert!(
                region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
                "PanelBody must dispatch `{id}` to `{component}`"
            );
            assert!(
                bridge_src.contains(rows),
                "EditorBridge must keep separate `{rows}` state"
            );
        }

        assert!(
            hierarchy_src.contains("export component AssetStructurePanel inherits Rectangle"),
            "Asset Structure must be the single asset-local authoring surface"
        );
        assert!(
            hierarchy_src.contains("title: \"World Hierarchy\";")
                && hierarchy_src.contains("title: \"Asset Structure\";")
                && hierarchy_src.contains("EditorBridge.asset-structure-kind + \" | \""),
            "hierarchy panels must visibly distinguish live world nodes from opened asset structure"
        );
        assert!(
            hierarchy_src.contains("placeholder: \"Filter Asset Structure\";"),
            "Asset Structure filter must use the exact panel name"
        );
        assert!(
            sinks_src.contains("fn set_world_hierarchy")
                && sinks_src.contains("fn set_asset_structure")
                && sinks_src.contains("fn set_node_asset_structure")
                && sinks_src.contains("fn set_ui_document_structure")
                && sinks_src.contains("fn set_css_stylesheet_structure"),
            "sink code must keep one world builder and one typed Asset Structure dispatcher"
        );
        assert!(
            !registry_src.contains("node-hierarchy")
                && !registry_src.contains("ui-hierarchy")
                && !region_src.contains("NodeHierarchyPanel")
                && !region_src.contains("UiHierarchyPanel")
                && !bridge_src.contains("node-hierarchy-rows")
                && !bridge_src.contains("ui-hierarchy-rows"),
            "old split Node/UI hierarchy panels must not remain as hidden compatibility surfaces"
        );
        assert!(
            !registry_src.contains("UI Node") && !hierarchy_src.contains("UI Node"),
            "UI must remain General-node authoring, not a fourth node dimension"
        );
        for src in [main_ui_src, region_src, hierarchy_src] {
            assert!(
                src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem")
                    && src.contains("EditorBridge.create-node-preset(entry.id);"),
                "node creation menus must be driven by managed node declaration entries"
            );
            assert!(
                !src.contains("title: \"UI Node\";"),
                "node creation menus must not expose UI as a node dimension"
            );
        }
    }

    #[test]
    fn viewport_is_world_only_and_asset_preview_owns_asset_scope() {
        let bridge_src = include_str!("../ui/bridge.slint");
        let region_src = include_str!("../ui/dock/region.slint");
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");
        let viewport_src = include_str!("../ui/panels/viewport.slint");
        let asset_preview_src = include_str!("../ui/panels/asset_preview.slint");
        let app_src = include_str!("app.rs");
        let viewport_input_src = include_str!("app/viewport_input.rs");
        let viewport_surfaces_src = include_str!("app/viewport_surfaces.rs");
        let sinks_src = include_str!("dock/sinks.rs");
        let preview_sink_src = include_str!("dock/sinks/preview.rs");

        for token in [
            "viewport-context-kind",
            "viewport-context-label",
            "viewport-context-detail",
            "viewport-context-message",
            "viewport-context-has-preview",
            "callback set-viewport-context(string)",
            "viewport-view-mode",
            "callback set-viewport-view-mode(int)",
        ] {
            assert!(
                bridge_src.contains(token),
                "EditorBridge must expose `{token}` for explicit Viewport authoring context"
            );
        }
        assert!(
            region_src.contains("tab.panel-id == \"world-hierarchy\"")
                && region_src.contains("set-viewport-context(\"world\")"),
            "selecting World Hierarchy may keep the world Viewport explicit"
        );
        assert!(
            !region_src.contains("set-viewport-context(\"asset\")")
                && !hierarchy_src.contains("EditorBridge.set-viewport-context(\"asset\")"),
            "Asset Structure must not silently switch the main Viewport into asset mode"
        );
        assert!(
            viewport_src.contains("property <bool> world-context")
                && viewport_src.contains("source: EditorBridge.viewport-frame")
                && viewport_src.contains("if root.world-context: Rectangle")
                && viewport_src
                    .contains("enabled: root.world-context && EditorBridge.has-selection"),
            "ViewportPanel must remain the world authoring surface with world input/actions"
        );
        assert!(
            viewport_src.contains("EditorBridge.set-viewport-view-mode(0)")
                && viewport_src.contains("EditorBridge.set-viewport-view-mode(1)")
                && viewport_src.contains("active: EditorBridge.viewport-view-mode == 0")
                && viewport_src.contains("active: EditorBridge.viewport-view-mode == 1")
                && viewport_src.contains("icon: Icons.cube")
                && viewport_src.contains("icon: Icons.grid")
                && viewport_input_src.contains("on_set_viewport_view_mode")
                && viewport_input_src.contains("ViewportViewMode::from_index"),
            "Viewport must expose an explicit 3D/2D authoring view switch wired to the renderer"
        );
        assert!(
            asset_preview_src.contains("source: EditorBridge.asset-preview-frame")
                && asset_preview_src.contains("EditorBridge.asset-preview-has-preview")
                && asset_preview_src.contains("EditorBridge.asset-preview-label")
                && asset_preview_src.contains("EditorBridge.asset-preview-detail"),
            "AssetPreviewPanel must own asset-local preview frame and status"
        );
        for token in [
            "asset-preview-frame",
            "asset-preview-px-width",
            "asset-preview-px-height",
            "asset-preview-label",
            "asset-preview-detail",
            "asset-preview-message",
            "asset-preview-has-preview",
            "asset-preview-ui-document",
            "asset-preview-ui-mode",
            "set-asset-preview-ui-mode",
        ] {
            assert!(
                bridge_src.contains(token),
                "EditorBridge must expose `{token}` for Asset Preview"
            );
        }
        assert!(
            asset_preview_src.contains("EditorBridge.asset-preview-ui-document")
                && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(0)")
                && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(1)")
                && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(2)")
                && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(3)")
                && app_src.contains("on_set_asset_preview_ui_mode")
                && app_src.contains("get_asset_preview_ui_mode"),
            "UIDocument Asset Preview must expose explicit document/overlay/camera/world modes"
        );
        assert!(
            region_src.contains("if panel-id == \"asset-preview\": AssetPreviewPanel"),
            "PanelBody must dispatch the Asset Preview panel"
        );
        assert!(
            !viewport_src.contains("EditorBridge.asset-preview-frame"),
            "ViewportPanel must not consume Asset Preview frame state"
        );
        for token in [
            "viewport-target-profiles",
            "viewport-target-profile-index",
            "set-viewport-target-profile",
            "EditorBridge.viewport-target-profiles",
        ] {
            assert!(
                !bridge_src.contains(token) && !viewport_src.contains(token),
                "Viewport must not expose render-target sizing controls; Game View owns preview sizing"
            );
        }
        assert!(
            viewport_surfaces_src.contains("fn is_known_viewport_context_kind")
                && viewport_surfaces_src.contains("kind == \"world\"")
                && viewport_surfaces_src.contains("sync_hierarchies_surfaces(window, &snapshot);")
                && app_src.contains("forward1!(on_set_viewport_context"),
            "Viewport surface helpers must validate the world-only context and rebuild hierarchy targets"
        );
        assert!(
            sinks_src.contains("mod preview")
                && preview_sink_src.contains("fn set_viewport_context")
                && preview_sink_src.contains("fn world_viewport_context")
                && preview_sink_src.contains("fn set_asset_preview_context")
                && preview_sink_src.contains("fn asset_preview_context"),
            "sink layer must publish world Viewport labels and separate Asset Preview labels"
        );
    }

    #[test]
    fn asset_preview_context_has_real_preview_paths() {
        let app_src = include_str!("app.rs");
        let preview_src = include_str!("app/viewport_preview.rs");
        let viewport_surfaces_src = include_str!("app/viewport_surfaces.rs");
        let shell_src = format!("{app_src}\n{preview_src}\n{viewport_surfaces_src}");
        let sinks_src = include_str!("dock/sinks.rs");
        for token in [
            "enum ViewportPreviewKey",
            "fn sync_authoring_viewport_preview",
            "fn sync_asset_preview",
            "asset_preview_renderer",
            "asset_preview_frame_requests",
            "fn sync_asset_preview_frame_surfaces",
            "fn asset_preview_target_asset",
            "fn asset_preview_world",
            "fn node_asset_preview_world",
            "fn ui_document_preview_surface_world",
            "fn ui_document_preview_world",
            "UiDocumentPreviewMode",
            "preview_mode",
        ] {
            assert!(
                shell_src.contains(token),
                "shell app source must keep `{token}` for isolated Node/UI Viewport rendering"
            );
        }
        assert!(
            !sinks_src.contains("preview is not implemented"),
            "Asset Preview context copy must not advertise an unimplemented Asset Structure preview"
        );
        assert!(
            shell_src.contains("get_asset_structure_selected_asset_id")
                && shell_src.contains("selected_asset_preview_asset(snapshot)")
                && !shell_src.contains(&["get_ui", "_hierarchy_selected_asset_id"].concat()),
            "Asset Preview must route through selected asset structure state, not old UI hierarchy state"
        );
    }

    #[test]
    fn panel_body_fallback_excludes_every_known_panel() {
        let region_src = include_str!("../ui/dock/region.slint");
        for (id, component) in [
            ("world-hierarchy", "WorldHierarchyPanel"),
            ("asset-structure", "AssetStructurePanel"),
            ("inspector", "InspectorPanel"),
            ("assets", "AssetsPanel"),
            ("log", "LogPanel"),
            ("debugger", "DebuggerPanel"),
            ("tasks", "TasksPanel"),
            ("profiler", "ProfilerPanel"),
            ("timeline", "TimelinePanel"),
            ("animation", "AnimationPanel"),
            ("viewport", "ViewportPanel"),
            ("asset-preview", "AssetPreviewPanel"),
            ("game-view", "GameViewPanel"),
        ] {
            assert!(
                region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
                "PanelBody must dispatch `{id}` to `{component}`"
            );
            assert!(
                region_src.contains(&format!("panel-id != \"{id}\"")),
                "PanelBody fallback must not cover the known `{id}` panel"
            );
        }
    }

    #[test]
    fn ui_document_preview_world_wraps_asset_in_explicit_screen_overlay_canvas() {
        let asset = AssetEntry::new(
            "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
            "HUD",
            "UIDocument",
            "ui/hud.html",
        );
        let world = ui_document_preview_world(&asset, UiDocumentPreviewMode::Overlay)
            .expect("valid preview world");
        assert_eq!(world.header.format_version, 1);
        assert_eq!(world.nodes.len(), 1);

        let node = &world.nodes[0];
        assert_eq!(node.dimension.as_deref(), Some("general"));
        assert!(node.transform_2d.is_none());
        assert!(node.transform_3d.is_none());

        let canvas = node
            .components
            .get("UICanvas")
            .and_then(toml::Value::as_table)
            .expect("UICanvas component");
        assert_eq!(
            canvas.get("Document").and_then(toml::Value::as_str),
            Some("e7ac48ca-a834-4c11-90e1-73cb2af7bc94")
        );
        assert_eq!(
            canvas.get("RenderMode").and_then(toml::Value::as_str),
            Some("ScreenSpaceOverlay")
        );
        assert_eq!(
            canvas.get("ScaleMode").and_then(toml::Value::as_str),
            Some("ScaleWithScreenSize")
        );
        assert_eq!(
            canvas.get("TargetWindow").and_then(toml::Value::as_integer),
            Some(0)
        );
        assert_eq!(
            canvas
                .get("ReferenceResolution")
                .and_then(toml::Value::as_array)
                .map(Vec::len),
            Some(2)
        );
        assert_eq!(
            canvas.get("ScreenMatchMode").and_then(toml::Value::as_str),
            Some("MatchWidthOrHeight")
        );
        assert_eq!(
            canvas
                .get("MatchWidthOrHeight")
                .and_then(toml::Value::as_float),
            Some(0.5)
        );
    }

    #[test]
    fn ui_document_preview_world_builds_camera_and_world_modes_with_required_refs() {
        let asset = AssetEntry::new(
            "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
            "HUD",
            "UIDocument",
            "ui/hud.html",
        );

        let camera_world =
            ui_document_preview_world(&asset, UiDocumentPreviewMode::Camera2D).unwrap();
        assert_eq!(camera_world.nodes.len(), 2);
        let camera = camera_world
            .nodes
            .iter()
            .find(|node| node.name == "UIPreviewCamera2D")
            .expect("synthetic camera node");
        assert_eq!(camera.dimension.as_deref(), Some("2d"));
        assert!(camera.components.contains_key("Camera2D"));
        let canvas = camera_world
            .nodes
            .iter()
            .find(|node| node.name == "UICanvasPreview")
            .expect("canvas node");
        let canvas_table = canvas
            .components
            .get("UICanvas")
            .and_then(toml::Value::as_table)
            .expect("UICanvas component");
        assert_eq!(
            canvas_table.get("RenderMode").and_then(toml::Value::as_str),
            Some("ScreenSpaceCamera")
        );
        assert_eq!(
            canvas_table
                .get("TargetCamera")
                .and_then(toml::Value::as_str),
            Some(camera.id.to_string().as_str())
        );

        let world_space =
            ui_document_preview_world(&asset, UiDocumentPreviewMode::World2D).unwrap();
        assert_eq!(world_space.nodes.len(), 3);
        assert!(
            world_space.nodes.iter().any(|node| {
                node.name == "UIPreviewCamera2D" && node.components.contains_key("Camera2D")
            }),
            "world-space asset preview should include a synthetic Camera2D view"
        );
        let placement = world_space
            .nodes
            .iter()
            .find(|node| node.name == "UIPreviewPlacement2D")
            .expect("synthetic placement node");
        assert_eq!(placement.dimension.as_deref(), Some("2d"));
        let canvas = world_space
            .nodes
            .iter()
            .find(|node| node.name == "UICanvasPreview")
            .expect("canvas node");
        let canvas_table = canvas
            .components
            .get("UICanvas")
            .and_then(toml::Value::as_table)
            .expect("UICanvas component");
        assert_eq!(
            canvas_table.get("RenderMode").and_then(toml::Value::as_str),
            Some("WorldSpace")
        );
        assert_eq!(
            canvas_table
                .get("WorldPlacement")
                .and_then(toml::Value::as_str),
            Some(placement.id.to_string().as_str())
        );
    }

    #[test]
    fn asset_structure_ui_templates_live_on_native_context_menu() {
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");
        let inspector_src = include_str!("../ui/panels/inspector.slint");
        let panel_start = hierarchy_src
            .find("export component AssetStructurePanel inherits Rectangle")
            .expect("AssetStructurePanel must exist");
        let panel = &hierarchy_src[panel_start..];

        assert!(
            !panel.contains("compact-template-buttons")
                && !panel.contains("tooltip: \"Add Panel\";")
                && !panel.contains("tooltip: \"Add Label\";")
                && !panel.contains("tooltip: \"Add Button\";")
                && !panel.contains("icon: Icons.plus;"),
            "UI template insertion must not live in visible toolbar buttons"
        );
        assert!(
            !inspector_src.contains("UiTemplateRow")
                && !inspector_src.contains("ui-template-row")
                && !inspector_src.contains("EditorBridge.insert-ui-template("),
            "Inspector must not expose visible UI template buttons; creation belongs on the Asset Structure context menu"
        );
        assert_eq!(
            panel
                .matches("ui-template-ctx := ContextMenuArea {")
                .count(),
            1,
            "Asset Structure must expose one native UI template context menu"
        );

        let menu_start = panel
            .find("ui-template-ctx := ContextMenuArea {")
            .expect("Asset Structure template context menu must exist");
        let menu_end = panel[menu_start..]
            .find("Rectangle {")
            .expect("context menu declaration should end before wrapped content")
            + menu_start;
        let menu = &panel[menu_start..menu_end];
        assert!(
            menu.contains("enabled: false;"),
            "UI template context menu auto-trigger must stay disabled and be shown by right-click handlers"
        );
        assert_eq!(
            menu.matches("enabled: EditorBridge.asset-structure-authorable;")
                .count(),
            4,
            "each UI template item must be gated on an authorable UIDocument asset"
        );
        for (title, call) in [
            ("Add Panel", "\"panel\");"),
            ("Add Label", "\"label\");"),
            ("Add Button", "\"button\");"),
            ("Add Image", "\"image\");"),
        ] {
            assert!(
                menu.contains(&format!("title: \"{title}\";")),
                "the context menu must expose `{title}`"
            );
            assert!(menu.contains(call), "{title} must call `{call}`");
        }

        let row_right_click_pos = panel
            .find("EditorBridge.select-asset-structure-row(row.id);")
            .expect("row right-click must select the target element");
        let row_branch = &panel[row_right_click_pos..];
        let row_show_pos = row_branch
            .find("ui-template-ctx.show(")
            .expect("row right-click must show the UI template menu");
        assert!(
            row_branch[..row_show_pos].contains("EditorBridge.select-asset-structure-row(row.id);"),
            "row right-click must select the element before showing template actions"
        );
        assert!(
            row_branch[..row_show_pos].contains("EditorBridge.tooltip-text = \"\";"),
            "row right-click must clear the overlay tooltip before showing the menu"
        );
        assert!(
            panel.contains("bg-context-touch := TouchArea {")
                && panel.matches("EditorBridge.asset-structure-authorable").count() >= 5
                && panel.contains("ui-template-ctx.show({"),
            "empty-space and row right-clicks must expose the same template menu only for authorable documents"
        );
    }

    /// INVARIANT: hierarchy row actions live on a NATIVE right-click context menu,
    /// not the old per-row "..." ellipsis button + hand-rolled PopupWindow. The
    /// ellipsis `NodeActionsButton` and the `node-menu` PopupWindow (with its
    /// detached anchor rectangle) are gone; a single panel-level `ContextMenuArea`
    /// hosts a `Menu` with the same actions, shown programmatically from the row's
    /// right-button branch. This guards the tombstone (no button / no popup) and the
    /// new shape: the Menu carries every action title, the gated items keep their
    /// enabled expressions, and the row right-click selects the node BEFORE `show()`
    /// (the items act on the selection, and the native menu blocks synchronously, so
    /// the select must run first). The hierarchy header create button is also gone:
    /// root creation is owned by the Node menu so it cannot drift from the toolbar.
    #[test]
    fn hierarchy_row_actions_use_native_context_menu() {
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");

        // Tombstone: the ellipsis button component and the node-menu PopupWindow
        // (plus its anchor) are gone.
        assert!(
            !hierarchy_src.contains("NodeActionsButton"),
            "the per-row ellipsis NodeActionsButton must be removed from hierarchy.slint"
        );
        assert!(
            !hierarchy_src.contains("node-menu"),
            "the hand-rolled node-menu PopupWindow (and its anchor) must be removed"
        );
        assert!(
            !hierarchy_src.contains("HierarchyCreateButton")
                && !hierarchy_src.contains("CreatePresetRow"),
            "the hierarchy header add icon and its create popup must be removed"
        );

        // Presence: exactly one panel-level ContextMenuArea hosting a Menu. Its
        // auto-trigger is dead (the row TouchAreas swallow right-down), so it must be
        // shown programmatically — `enabled: false` makes that explicit.
        assert_eq!(
            hierarchy_src
                .matches("node-ctx := ContextMenuArea {")
                .count(),
            1,
            "the hierarchy panel must wrap its content in one ContextMenuArea (node-ctx)"
        );
        assert!(
            hierarchy_src.contains("enabled: false;"),
            "the ContextMenuArea auto-trigger must be disabled; the row shows it via show()"
        );

        // The Menu carries every action title, in popup order, as plain text items
        // (no `icon:` — native macOS menus are text-only, matching the MenuBar).
        // "Create Child Node" is a managed-declaration-driven submenu; its title
        // is still present as the submenu title.
        for title in [
            "Create Child Node",
            "Rename",
            "Duplicate",
            "Save as Node Asset",
            "Mark for Reparent",
            "Move Marked Here",
            "Delete",
        ] {
            assert!(
                hierarchy_src.contains(&format!("title: \"{title}\";")),
                "the context menu must keep the `{title}` action as a MenuItem title"
            );
        }

        // The Create Child Node submenu iterates managed declarations and gates
        // them to the dimensions a child may legally hang off the selected parent:
        // general always, dimensional entries only under a same-dimension parent.
        // The right-click selects the row first, so `create-target-dimension`
        // reflects the clicked parent.
        assert!(
            hierarchy_src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem"),
            "the Create Child Node submenu must be driven by managed node declarations"
        );
        assert!(
            hierarchy_src.contains(
                "enabled: entry.dimension == \"general\" || EditorBridge.create-target-dimension == entry.dimension;"
            ),
            "managed Create Child entries must be gated by declaration dimension"
        );

        // The gated items keep their enabled expressions. Rename's
        // gate spans two lines; match the load-bearing operands rather than the
        // exact wrap so a reflow does not break the guard.
        assert!(
            hierarchy_src.contains("enabled: EditorBridge.inspector-can-rename")
                && hierarchy_src.contains("&& EditorBridge.inspector-selection-count == 1;"),
            "Rename must stay gated on inspector-can-rename && one-node selection"
        );
        assert!(
            hierarchy_src.contains("enabled: EditorBridge.inspector-selection-count == 1;"),
            "Save as Node Asset must stay gated on a single-node selection"
        );
        assert!(
            hierarchy_src.contains("enabled: EditorBridge.reparent-mark-status != \"\";"),
            "Move Marked Here must stay gated on a pending reparent mark"
        );

        // Each item fires the matching EditorBridge callback. The Create Child Node
        // submenu passes the managed declaration id through the same callback the
        // Node menu uses; from the hierarchy context menu they parent under the
        // selection when legal.
        for call in [
            "EditorBridge.create-node-preset(entry.id);",
            "EditorBridge.renaming-node-id = EditorBridge.selected-node-id;",
            "EditorBridge.duplicate-node();",
            "EditorBridge.save-node-asset();",
            "EditorBridge.mark-reparent-source();",
            "EditorBridge.move-into-selected();",
            "EditorBridge.delete-node();",
        ] {
            assert!(
                hierarchy_src.contains(call),
                "the context menu must keep firing `{call}`"
            );
        }

        // The row's right-button branch selects the node BEFORE showing the menu
        // (Unity-style: items act on the selection), and `show()` is the last act.
        let down_pos = hierarchy_src
            .find("event.button == PointerEventButton.right")
            .expect("the row TouchArea must add a right-button branch");
        let branch = &hierarchy_src[down_pos..];
        let select_pos = branch
            .find("EditorBridge.select-node(row.id);")
            .expect("the right-click branch must select the row's node");
        let show_pos = branch
            .find("node-ctx.show(")
            .expect("the right-click branch must show the context menu");
        assert!(
            select_pos < show_pos,
            "the right-click branch must select the node BEFORE node-ctx.show() so the \
             synchronously-blocking native menu's items act on the freshly-selected node"
        );
        // The overlay tooltip is cleared so it does not linger over the native menu.
        assert!(
            branch[..show_pos].contains("EditorBridge.tooltip-text = \"\";"),
            "the right-click branch must clear the overlay tooltip before show()"
        );
    }

    /// `reference-picker-opened` makes the picker-open kind/asset-kind main-owned
    /// (so a floating picker is not clobbered by the view-state mirror). Like every
    /// panel action it must be forwarded floating-to-main, or opening a reference
    /// picker in a floated Inspector window would write the floating bridge and
    /// never reach the main-owned state the sink reads.
    #[test]
    fn reference_picker_opened_is_forwarded() {
        let forwarder_src = include_str!("app/floating_forwarders.rs");
        let forwarders = forwarder_block(forwarder_src);
        assert!(
            forwarders.contains("on_reference_picker_opened"),
            "reference-picker-opened must be forwarded in \
             wire_floating_action_forwarders so a floating picker reaches main-owned state"
        );
    }

    /// The floating window must own a root FocusScope with the same recovery as
    /// MainWindow: `give-root-focus` (the focus-window-root target) plus a
    /// `changed has-focus` that clears `text-input-focused`. Without it a popup
    /// search field opened in a floating window could not restore focus to that
    /// window's own root on close.
    #[test]
    fn floating_window_has_root_focus_recovery() {
        let region_src = include_str!("../ui/dock/region.slint");
        assert!(
            region_src.contains("public function give-root-focus()"),
            "FloatingPanelWindow must expose give-root-focus for focus-window-root"
        );
        assert!(
            region_src.contains("root-scope := FocusScope"),
            "FloatingPanelWindow must wrap its content in a root FocusScope"
        );
        assert!(
            region_src.contains("EditorBridge.set-text-focus(false)"),
            "FloatingPanelWindow's root scope must clear text-input-focused when it \
             regains focus (e.g. after a popup search field closes)"
        );
    }

    /// INVARIANT: every panel's (and the dock tab strip's) LEADING content inset —
    /// the gap from the left border to the first glyph/icon — is the single shared
    /// `Theme.content-inset`, so the first column lines up at the same distance
    /// across every surface. The user complained that panels sat at inconsistent
    /// distances (4 / 6 / 10 px) from their borders; normalizing the leading inset
    /// to one constant is the fix. This guards against a new panel (or an edit to
    /// an existing one) reintroducing a bespoke leading inset.
    ///
    /// Tree-row leading insets add `depth * indent-step` and the inspector's deeper
    /// columns add a fixed delta, both ON TOP of `content-inset`, so those sites are
    /// asserted to reference `content-inset` rather than to equal a literal.
    /// Deliberately NOT asserted (internal gutters, not border-to-content): the
    /// profiler detail-column 4px gutters, the grid-tile 6px card padding, field /
    /// reference-control inner padding, and the floating overlay insets.
    #[test]
    fn all_panel_insets_use_content_inset() {
        // The shared constant exists and is the 8px the tab strip already used.
        let theme_src = include_str!("../ui/theme.slint");
        assert!(
            theme_src.contains("out property <length> content-inset: 8px;"),
            "Theme.content-inset must be defined as the shared 8px leading inset"
        );

        let region_src = include_str!("../ui/dock/region.slint");
        let hierarchy_src = include_str!("../ui/panels/hierarchy.slint");
        let assets_src = include_str!("../ui/panels/assets.slint");
        let log_src = include_str!("../ui/panels/log.slint");
        let debugger_src = include_str!("../ui/panels/debugger.slint");
        let tasks_src = include_str!("../ui/panels/tasks.slint");
        let profiler_src = include_str!("../ui/panels/profiler.slint");
        let game_view_src = include_str!("../ui/panels/game_view.slint");
        let viewport_src = include_str!("../ui/panels/viewport.slint");
        let inspector_src = include_str!("../ui/panels/inspector.slint");

        // Every normalized leading-inset site references the shared constant. The
        // count is the minimum a faithful normalization keeps; an edit may add more
        // (a new panel reusing the inset) but must never drop below it.
        let sites: &[(&str, &str, usize)] = &[
            // Dock tab strips: docked per-tab leading + floating tab leading.
            ("region.slint", region_src, 2),
            // Hierarchy: reparent-mark strip, filter header, tree rows.
            ("hierarchy.slint", hierarchy_src, 3),
            // Assets: folder-tree rows, breadcrumb header, selection strip,
            // dense-list folder rows, dense-list asset rows.
            ("assets.slint", assets_src, 5),
            // Log: action strip, log rows, selected-detail pane.
            ("log.slint", log_src, 3),
            // Debugger: status strip + diagnostic rows.
            ("debugger.slint", debugger_src, 2),
            // Tasks: job rows + footer strip.
            ("tasks.slint", tasks_src, 2),
            // Profiler: controls strip (the detail-column 4px gutters stay).
            ("profiler.slint", profiler_src, 1),
            // Game View: header strip.
            ("game_view.slint", game_view_src, 1),
            // Viewport: bottom status strip.
            ("viewport.slint", viewport_src, 1),
            // Inspector: node_asset strip + node footer + asset footer (the
            // absolute-x leading columns are asserted separately below).
            ("inspector.slint", inspector_src, 3),
        ];
        for (name, src, min) in sites {
            let n = src.matches("Theme.content-inset").count();
            assert!(
                n >= *min,
                "{name}: expected at least {min} leading insets to reference \
                 Theme.content-inset, found {n}"
            );
        }

        // The inspector's absolute-x leading columns (header checkbox/chevron,
        // section-header chevron, field-row leading) are anchored to the constant
        // so every indent level shifts together; deeper columns add their delta.
        for needle in [
            "property <length> checkbox-x: Theme.content-inset;",
            "property <length> chevron-x: Theme.content-inset;",
            "property <length> leading-padding: Theme.content-inset + 6px;",
        ] {
            assert!(
                inspector_src.contains(needle),
                "inspector.slint must anchor its leading column to the constant: `{needle}`"
            );
        }

        // No normalized header/row leading inset still uses the legacy per-strip
        // (`panel-pad-h`) or per-row (`row-pad-h`) horizontal pads: those left a
        // 6px gap while the tab strip used 8px, which is exactly the inconsistency
        // being removed. The constants stay defined (other chrome may still use
        // them), but no leading inset references them anymore.
        for (name, src) in [
            ("hierarchy.slint", hierarchy_src),
            ("assets.slint", assets_src),
            ("log.slint", log_src),
            ("debugger.slint", debugger_src),
            ("tasks.slint", tasks_src),
            ("profiler.slint", profiler_src),
            ("game_view.slint", game_view_src),
        ] {
            assert!(
                !src.contains("padding-left: Theme.panel-pad-h")
                    && !src.contains("padding-left: Theme.row-pad-h"),
                "{name}: a leading inset still uses panel-pad-h / row-pad-h; \
                 normalize it to Theme.content-inset"
            );
        }
    }

    #[test]
    fn game_view_input_surface_covers_rendered_frame() {
        let game_view_src = include_str!("../ui/panels/game_view.slint");
        let touch = game_view_src
            .find("TouchArea {")
            .expect("Game View must declare a pointer input TouchArea");
        let tail = &game_view_src[touch..];

        assert!(
            tail.contains("width: 100%;") && tail.contains("height: 100%;"),
            "Game View pointer input must cover the rendered frame so runtime UI hit-testing uses the same area the player sees"
        );
    }

    /// INVARIANT: the top-strip transport cluster sits FLAT on the toolbar — the
    /// three Play/Pause/Step segments are parented directly on the strip with no
    /// wrapping bordered/rounded `header-bg` box. The user reported the buttons
    /// reading as a boxed-off widget ("the top right play pause button should be
    /// directly on the top panel"); the fix drops the enclosing Rectangle and
    /// lays the `cluster` HorizontalLayout straight onto the strip, each
    /// TransportButton drawing its own hover/active chrome. The cluster's
    /// trailing edge is anchored to `Theme.content-inset` so it respects the same
    /// edge distance as every other panel.
    ///
    /// The match is scoped to the strip block — from the toolbar-strip-height
    /// Rectangle that opens the strip up to the `cluster :=` layout — so an
    /// unrelated `header-bg` elsewhere in the (large) file can't mask a
    /// regression here.
    #[test]
    fn transport_cluster_has_no_enclosing_box() {
        let main_src = include_str!("../ui/main.slint");

        // Locate the toolbar strip and the transport cluster within it.
        let strip_marker = "height: Theme.toolbar-strip-height;";
        let strip_start = main_src
            .find(strip_marker)
            .expect("toolbar strip (Theme.toolbar-strip-height Rectangle) must exist");
        let cluster_marker = "cluster := HorizontalLayout {";
        let cluster_start = main_src
            .find(cluster_marker)
            .expect("transport cluster HorizontalLayout must exist");
        assert!(
            cluster_start > strip_start,
            "the transport cluster must live inside the toolbar strip"
        );

        // The strip-to-cluster region holds only the strip background, the bottom
        // hairline, and the cluster's leading comment — no wrapping box. A
        // `header-bg` background here would be the old enclosing Rectangle.
        let strip_head = &main_src[strip_start..cluster_start];
        assert!(
            !strip_head.contains("Theme.header-bg"),
            "the transport cluster must NOT be wrapped in a header-bg box; \
             parent the cluster directly on the strip"
        );
        // The old box also carried its own rounded border; with the box gone,
        // neither a border nor a radius should appear before the cluster.
        assert!(
            !strip_head.contains("border-radius: 4px"),
            "no rounded enclosing box should precede the transport cluster"
        );

        // The cluster itself is the bare layout (no background / border of its
        // own) and is pinned to the shared trailing inset.
        let cluster_block = &main_src[cluster_start..];
        let cluster_body_end = cluster_block
            .find("TransportButton {")
            .expect("cluster must contain a TransportButton");
        let cluster_header = &cluster_block[..cluster_body_end];
        assert!(
            cluster_header.contains("parent.width - self.width - Theme.content-inset"),
            "the transport cluster's trailing edge must honour Theme.content-inset"
        );
        for forbidden in ["background:", "border-width", "border-radius"] {
            assert!(
                !cluster_header.contains(forbidden),
                "the transport cluster layout must not declare `{forbidden}`: \
                 it sits flat on the strip with no enclosing box"
            );
        }
    }

    /// INVARIANT: transport menu items and buttons must read the explicit
    /// capabilities produced from `PlaySessionState`, not re-derive actions from
    /// broad `is-playing` / `is-paused` booleans. Transitional states such as
    /// Starting, Stepping, and Stopping must show the exact backend commands that
    /// can run.
    #[test]
    fn transport_chrome_uses_play_capability_properties() {
        for (name, src) in [
            ("main.slint", include_str!("../ui/main.slint")),
            ("region.slint", include_str!("../ui/dock/region.slint")),
        ] {
            for required in [
                "EditorBridge.can-stop-play",
                "EditorBridge.can-enter-play",
                "EditorBridge.can-pause-play",
                "EditorBridge.can-step-frame",
            ] {
                assert!(
                    src.contains(required),
                    "{name}: transport chrome must bind to `{required}`"
                );
            }
            for forbidden in [
                "enabled: EditorBridge.is-playing || !EditorBridge.is-building",
                "enabled: EditorBridge.is-playing;",
                "enabled: EditorBridge.is-playing && EditorBridge.is-paused",
            ] {
                assert!(
                    !src.contains(forbidden),
                    "{name}: transport chrome must not use the old coarse gate `{forbidden}`"
                );
            }
        }
        assert!(
            include_str!("../ui/main.slint")
                .contains("EditorBridge.is-playing ? EditorBridge.play-state-label : \"\""),
            "main.slint status bar must show the exact play-state label while play mode is active"
        );
    }

    /// INVARIANT: the Debugger header reports the exact play state label exported
    /// by Rust. It must not collapse Starting/Stepping/Stopping/Failed into a
    /// generic running/paused text derived from two booleans.
    #[test]
    fn debugger_header_uses_exact_play_state_label() {
        let debugger_src = include_str!("../ui/panels/debugger.slint");
        let region_src = include_str!("../ui/dock/region.slint");
        assert!(
            debugger_src.contains("play-state-label"),
            "DebuggerPanel must expose the exact play-state label"
        );
        assert!(
            debugger_src.contains("\"Play session: \" + root.play-state-label"),
            "DebuggerPanel header must render the exact play-state label"
        );
        assert!(
            !debugger_src.contains("Play session running")
                && !debugger_src.contains("Play session paused"),
            "DebuggerPanel must not synthesize generic running/paused labels"
        );
        assert!(
            region_src.contains("play-state-label: EditorBridge.play-state-label;"),
            "PanelBody must feed the bridge's exact play-state label into DebuggerPanel"
        );
    }

    /// INVARIANT: a DockLeaf draws NO outline of its own. The user reported
    /// "multiple parallel gray lines" between adjacent panels: each leaf used to
    /// stamp a 1px border on all four sides, so two leaves flanking a gutter showed
    /// two leaf borders PLUS the splitter's 2px rest stripe — up to four lines in
    /// the 4px gap. The fix drops the leaf's border-width/color/radius entirely;
    /// the single hairline between panels is now only the splitter rest stripe
    /// (guarded by `splitter_rest_stripe_is_single_line`). This asserts the leaf
    /// root declares no resting border so a future edit can't reintroduce the
    /// doubled lines.
    ///
    /// The match is scoped to the DockLeaf root block (its `background:
    /// Theme.panel-bg;` line up to the first child `Rectangle {`) so unrelated,
    /// legitimate borders elsewhere in the file — the dock-out icon's hover button
    /// radius and the transient drop-highlight overlays — don't trip the guard.
    #[test]
    fn dock_leaf_has_no_self_border() {
        let region_src = include_str!("../ui/dock/region.slint");
        let leaf_marker = "export component DockLeaf inherits Rectangle {";
        let start = region_src
            .find(leaf_marker)
            .expect("DockLeaf component must exist");
        // The leaf root's own properties run from the component header to its first
        // child element (the tab-strip `Rectangle {`). Borders are only declared in
        // that header region; everything after is child chrome.
        let after_header = &region_src[start + leaf_marker.len()..];
        let body_start = after_header
            .find("Rectangle {")
            .expect("DockLeaf must contain a child Rectangle (the tab strip)");
        let root_block = &after_header[..body_start];
        assert!(
            root_block.contains("background: Theme.panel-bg;"),
            "sanity: the captured DockLeaf root block should hold its background"
        );
        for forbidden in ["border-width", "border-color", "border-radius"] {
            assert!(
                !root_block.contains(forbidden),
                "DockLeaf root must not declare `{forbidden}`: leaves draw no self-\
                 outline, or adjacent panels stack doubled gray lines along the gutter"
            );
        }
    }

    /// INVARIANT: the splitter's RESTING separator is exactly one 1px hairline in
    /// `Theme.border` — the sole line shown between two adjacent panels. The active
    /// (hover/drag) affordance still swells to 4px accent with grip dots; that is
    /// deliberately unchanged. This guards the rest dimensions against drifting back
    /// to the old 2px stripe (which, stacked against the former leaf borders, read as
    /// a thick smudge of gray lines) and against the rest color losing `Theme.border`.
    #[test]
    fn splitter_rest_stripe_is_single_line() {
        let region_src = include_str!("../ui/dock/region.slint");
        // The rest/active stripe is the SplitHandle child whose size ternaries pick
        // 1px at rest and 4px when active, colored border-at-rest / accent-when-active.
        assert!(
            region_src.contains("width: sp.vertical ? (root.active ? 4px : 1px) : parent.width;"),
            "splitter rest stripe width must be 1px (active 4px) on the vertical axis"
        );
        assert!(
            region_src.contains("height: sp.vertical ? parent.height : (root.active ? 4px : 1px);"),
            "splitter rest stripe height must be 1px (active 4px) on the horizontal axis"
        );
        assert!(
            region_src.contains("background: root.active ? Theme.accent : Theme.border;"),
            "splitter rest stripe must paint Theme.border at rest (Theme.accent when active)"
        );
        // Belt-and-suspenders: the old 2px rest size must be gone from the stripe.
        assert!(
            !region_src.contains("(root.active ? 4px : 2px)"),
            "the old 2px splitter rest stripe must be replaced by the 1px hairline"
        );
    }

    /// INVARIANT: panel re-docking is drag-based, not button-based. The user asked
    /// for "drag focus instead of button based"; the per-tab dock-out icon (and its
    /// `dock-out-panel` callback) were removed in favor of a hand-rolled tab drag.
    /// This asserts the button and its callback are gone from the UI and the Rust
    /// wiring so a regression can't quietly reintroduce the old affordance. The
    /// `dock-floating-panel` fallback (the floating-window header's dock-back button
    /// and the Window menu) deliberately stays.
    #[test]
    fn dock_out_button_and_callback_are_removed() {
        let region_src = include_str!("../ui/dock/region.slint");
        let bridge_src = include_str!("../ui/bridge.slint");
        let main_src = include_str!("main.rs");

        assert!(
            !region_src.contains("dock-out-panel"),
            "the per-tab dock-out button (dock-out-panel) must be removed from region.slint"
        );
        assert!(
            !region_src.contains("Dock out "),
            "the dock-out tooltip must be gone with the button"
        );
        assert!(
            !bridge_src.contains("callback dock-out-panel"),
            "the dock-out-panel callback must be removed from the bridge"
        );
        // Match the call-site patterns. The needles are assembled at runtime from
        // fragments so this assertion's own source (scanned via include_str! of
        // main.rs) does not contain the contiguous string it searches for.
        let handler_needle = format!("bridge.on_{}", "dock_out_panel");
        let forwarder_needle = format!("forward1!(on_{}", "dock_out_panel");
        assert!(
            !main_src.contains(&handler_needle),
            "the dock-out-panel handler registration must be removed from main.rs"
        );
        assert!(
            !main_src.contains(&forwarder_needle),
            "the dock-out-panel floating forwarder must be removed from main.rs"
        );
        // The floating-window dock-back fallback survives.
        assert!(
            region_src.contains("EditorBridge.dock-floating-panel(root.panel-id)"),
            "the floating-window header must keep its dock-floating-panel button"
        );
    }

    /// INVARIANT: the per-tab drag is a hand-rolled TouchArea, and the panel-tab
    /// drag mime ("application/x-acacia-panel") is gone from the ENTIRE codebase.
    /// Slint's DragArea has no move stream / avatar / pre-release hover feedback, so
    /// the Unity-style drag-dock is streamed through a TouchArea's synchronous
    /// `moved`/`pointer-event` (mirroring the hierarchy reparent drag). The asset
    /// drag mime ("application/x-acacia-asset", used by hierarchy/inspector/assets)
    /// must stay untouched.
    #[test]
    fn panel_tab_drag_is_touch_area_with_no_mime() {
        let region_src = include_str!("../ui/dock/region.slint");
        let bridge_src = include_str!("../ui/bridge.slint");

        // The tab strip's per-tab loop is a Rectangle hosting a TouchArea (not a
        // DragArea), firing the hand-rolled drag callbacks.
        assert!(
            region_src.contains("for tab[ti] in leaf.tabs: Rectangle {"),
            "the per-tab control must be a plain Rectangle (drag handled by an inner TouchArea)"
        );
        assert!(
            region_src.contains("EditorBridge.panel-drag-started(tab.panel-id)")
                && region_src.contains("EditorBridge.panel-drag-moved(")
                && region_src.contains("EditorBridge.panel-drag-dropped("),
            "the tab TouchArea must fire panel-drag-started/moved/dropped"
        );
        // The tab still selects below the drag threshold.
        assert!(
            region_src.contains("EditorBridge.select-tab(root.leaf-index, ti)"),
            "a sub-threshold tab release must still select the tab"
        );
        let tab_loop_start = region_src
            .find("for tab[ti] in leaf.tabs: Rectangle {")
            .expect("the per-tab loop must exist");
        let tab_loop_block = &region_src[tab_loop_start..];
        let label_pos = tab_loop_block
            .find("label := Text")
            .expect("the tab label must exist");
        let touch_pos = tab_loop_block
            .find("tab-touch := TouchArea {")
            .expect("the tab hit target must exist");
        assert!(
            touch_pos > label_pos,
            "the tab TouchArea must be declared after the label so it stays topmost"
        );
        let tab_touch_start = region_src
            .find("tab-touch := TouchArea {")
            .expect("the per-tab TouchArea must exist");
        let tab_touch_block = &region_src[tab_touch_start..];
        let tab_touch_end = tab_touch_block
            .find("TooltipBubble")
            .expect("the tab tooltip follows the hit target");
        let tab_touch_block = &tab_touch_block[..tab_touch_end];
        for needle in ["x: 0;", "y: 0;", "width: 100%;", "height: 100%;"] {
            assert!(
                tab_touch_block.contains(needle),
                "the tab TouchArea must fill the visible tab hit target: `{needle}`"
            );
        }

        // The panel mime is gone from every UI source; the asset mime stays.
        for (name, src) in [
            ("region.slint", region_src),
            ("bridge.slint", bridge_src),
            ("assets.slint", include_str!("../ui/panels/assets.slint")),
            (
                "hierarchy.slint",
                include_str!("../ui/panels/hierarchy.slint"),
            ),
            (
                "inspector.slint",
                include_str!("../ui/panels/inspector.slint"),
            ),
            ("main.slint", include_str!("../ui/main.slint")),
        ] {
            assert!(
                !src.contains("application/x-acacia-panel"),
                "{name} must not reference the removed panel-drag mime"
            );
        }
        // The asset-drag mime is untouched (the hierarchy/inspector DropAreas).
        assert!(
            include_str!("../ui/panels/hierarchy.slint").contains("application/x-acacia-asset"),
            "the asset-drag mime must remain for the hierarchy drop target"
        );
    }

    /// INVARIANT: the panel-tab drag globals that a floating tab reads (the active
    /// flag and the dragged panel id) are mirrored to every floating bridge by
    /// `copy_bridge_view_state`. The drag handlers run on MAIN (floating tabs
    /// forward their coordinates there); without the mirror, a floating tab's
    /// release/`moved` comparison against `panel-drag-panel-id` would never match,
    /// so dragging a tab in a floating window would be inert.
    #[test]
    fn panel_drag_state_is_synced_to_floating_windows() {
        let surface_sync_src = include_str!("app/surface_sync.rs");
        let start = surface_sync_src
            .find("fn copy_bridge_view_state")
            .expect("copy_bridge_view_state must exist");
        let body = &surface_sync_src[start..];
        let end = body
            .find("\nfn ")
            .map(|n| start + n)
            .unwrap_or(surface_sync_src.len());
        let body = &surface_sync_src[start..end];
        for setter in [
            "set_panel_drag_active(source.get_panel_drag_active())",
            "set_panel_drag_panel_id(source.get_panel_drag_panel_id())",
            "set_panel_drag_title(source.get_panel_drag_title())",
        ] {
            assert!(
                body.contains(setter),
                "copy_bridge_view_state must mirror the panel-drag state: `{setter}`"
            );
        }
    }

    /// INVARIANT: the panel-tab drag callbacks are forwarded floating-to-main, like
    /// every other panel action. The single DockState + drag overlay live on the
    /// MAIN window; a tab dragged in a floating window must reach them or the drag
    /// is a silent no-op. The dock-area origin (which translates the floating
    /// window's window-relative drag coordinates) is forwarded too.
    #[test]
    fn panel_drag_callbacks_are_forwarded() {
        let forwarder_src = include_str!("app/floating_forwarders.rs");
        let forwarders = forwarder_block(forwarder_src);
        for on_ident in [
            "on_panel_drag_started",
            "on_panel_drag_moved",
            "on_panel_drag_dropped",
            "on_dock_area_origin",
        ] {
            assert!(
                forwarders.contains(on_ident),
                "wire_floating_action_forwarders must forward `{on_ident}` \
                 so a floating-window tab drag reaches main"
            );
        }
    }

    /// INVARIANT: the drag overlay (avatar + drop-zone preview) is gated on
    /// `panel-drag-active` and declared near-LAST in the MainWindow root, so
    /// Slint's declaration-order z-stacking floats it above every other surface
    /// (dock leaves, splitters, the New Project dialog). It draws the squares-2x2
    /// heroicon (`Icons.grid`), never a hand-drawn glyph. The ONLY root child
    /// permitted after it is the window-root TooltipLayer, which must float above
    /// even the drag avatar.
    #[test]
    fn panel_drag_overlay_is_gated_and_declared_last() {
        let main_src = include_str!("../ui/main.slint");

        // Root-level overlays are gated by a 4-space-indented `if EditorBridge.…`
        // (deeper-nested `if`s, like the preview's own zone gate, carry more
        // indentation). The drag overlay must be the LAST such root overlay save
        // for the tooltip painter.
        let root_gate = "\n    if EditorBridge.panel-drag-active: Rectangle {";
        let gate_pos = main_src
            .find(root_gate)
            .expect("the drag overlay must be a root-level child gated on panel-drag-active");

        // The New Project dialog (the other root overlay) must precede it.
        let dialog_pos = main_src
            .find("\n    if EditorBridge.new-project-dialog-open: NewProjectDialog {")
            .expect("the New Project dialog overlay must exist");
        assert!(
            dialog_pos < gate_pos,
            "the drag overlay must be declared after the New Project dialog (last in the root)"
        );
        // The only ROOT-level gated child permitted after the drag overlay is the
        // tooltip painter, which must float above even the drag avatar.
        let tail = &main_src[gate_pos + root_gate.len()..];
        let after_overlay: Vec<&str> = tail
            .match_indices("\n    if EditorBridge.")
            .map(|(i, _)| tail[i + 1..].lines().next().unwrap_or("").trim())
            .collect();
        assert!(
            after_overlay
                .iter()
                .all(|line| line.contains("TooltipLayer")),
            "only the TooltipLayer may be a root-level gated child after the drag overlay, found: {after_overlay:?}"
        );
        assert!(
            tail.contains("TooltipLayer {"),
            "the TooltipLayer must be declared after the drag overlay so tooltips float on top"
        );
        // Scope the avatar/heroicon checks to the overlay body.
        let tail = &main_src[gate_pos..];

        // The avatar uses the genuine squares-2x2 heroicon, and the preview decodes
        // the zone encoding (center fill vs edge half-pane).
        assert!(
            tail.contains("source: Icons.grid;"),
            "the folded-square avatar must use the Icons.grid (squares-2x2) heroicon"
        );
        assert!(
            tail.contains("EditorBridge.panel-drag-title"),
            "the avatar must show the dragged panel's title"
        );
        assert!(
            tail.contains("EditorBridge.panel-drag-hovered-zone >= 0"),
            "the drop-zone preview must be gated on a resolved hovered zone"
        );
    }

    /// INVARIANT: the dock-area origin is reported from a FRESH
    /// `absolute-position` read at the instant a tab drag arms (region.slint),
    /// never from an init-time or `changed absolute-position` push in
    /// main.slint. `absolute-position` is not reactive to layout moves, so a
    /// one-shot report goes stale (pre-layout zero) and shifts every drag
    /// hit-test and zone preview by the height of the chrome above the dock —
    /// live symptom: a toolbar-strip drop split the top leaf instead of
    /// floating, and previews drew 30px above the leaves.
    #[test]
    fn dock_area_origin_is_reported_at_drag_arm() {
        let region_src = include_str!("../ui/dock/region.slint");
        let arm = region_src
            .find("EditorBridge.panel-drag-started(")
            .expect("the tab drag-arm site must exist in region.slint");
        let report = region_src[..arm]
            .rfind("EditorBridge.dock-area-origin(")
            .expect("the drag-arm site must report a fresh dock-area origin first");
        assert!(
            region_src[report..arm].contains("root.absolute-position.x - root.leaf.x")
                && region_src[report..arm].contains("root.absolute-position.y - root.leaf.y"),
            "the origin must be the leaf's fresh window position minus its solved area rect"
        );

        let main_src = include_str!("../ui/main.slint");
        assert!(
            !main_src.contains("EditorBridge.dock-area-origin("),
            "main.slint must not push the dock-area origin (such reports go stale)"
        );
    }

    /// INVARIANT: a single window-root TooltipLayer paints tooltips above all
    /// chrome in every OS window. Inline TooltipBubble rectangles were clipped by
    /// `clip: true` ancestors and out-stacked by declaration order, so the painter
    /// must live LAST in each window root — after the panel-drag overlay in
    /// MainWindow, and inside FloatingPanelWindow.
    #[test]
    fn tooltip_layer_present_in_both_windows_after_drag_overlay() {
        let main_src = include_str!("../ui/main.slint");
        let region_src = include_str!("../ui/dock/region.slint");

        // MainWindow: the TooltipLayer is declared AFTER the panel-drag overlay
        // (gated on panel-drag-active), so its instantiation index is higher.
        let overlay = main_src
            .find("if EditorBridge.panel-drag-active:")
            .expect("the panel-drag overlay must exist in main.slint");
        let layer = main_src
            .find("TooltipLayer {")
            .expect("main.slint must instantiate a TooltipLayer");
        assert!(
            layer > overlay,
            "the TooltipLayer must be declared after the panel-drag overlay so it draws on top"
        );
        assert!(
            main_src.contains("if EditorBridge.tooltip-text != \"\": TooltipLayer {"),
            "main.slint must gate the TooltipLayer on non-empty tooltip text"
        );

        // FloatingPanelWindow carries its own verbatim-duplicate TooltipLayer.
        assert!(
            region_src.contains("if EditorBridge.tooltip-text != \"\": TooltipLayer {"),
            "region.slint's FloatingPanelWindow must instantiate a gated TooltipLayer"
        );
    }

    /// INVARIANT: TooltipBubble is now an invisible reporter — no fill/border, just
    /// a `changed shown` handler that publishes its text + absolute position to the
    /// EditorBridge tooltip globals. The painting moved to TooltipLayer.
    #[test]
    fn tooltip_bubble_is_invisible_reporter() {
        let widgets_src = include_str!("../ui/widgets.slint");
        let start = widgets_src
            .find("export component TooltipBubble")
            .expect("TooltipBubble must exist in widgets.slint");
        let rest = &widgets_src[start..];
        let end = rest
            .find("\nexport component")
            .map(|n| start + n)
            .expect("TooltipBubble must be followed by another export");
        let bubble = &widgets_src[start..end];

        assert!(
            !bubble.contains("background:"),
            "the TooltipBubble reporter must not paint a fill (it reports, the layer paints)"
        );
        assert!(
            !bubble.contains("border-width:"),
            "the TooltipBubble reporter must not paint a border"
        );
        assert!(
            bubble.contains("changed shown =>"),
            "the TooltipBubble reporter must publish through a `changed shown` handler"
        );
        assert!(
            bubble.contains("changed text =>"),
            "the TooltipBubble reporter must republish when dynamic tooltip text changes while hovered"
        );
        assert!(
            bubble.contains("EditorBridge.tooltip-text = root.text")
                && bubble.contains("self.absolute-position.x")
                && bubble.contains("EditorBridge.tooltip-claim == root.my-claim"),
            "the reporter must publish text + absolute position and guard the hide by claim"
        );

        // The painter (TooltipLayer) keeps the bubble fill the inline bubble had.
        assert!(
            widgets_src.contains("export component TooltipLayer"),
            "widgets.slint must export the TooltipLayer painter"
        );
        let layer_start = widgets_src
            .find("export component TooltipLayer")
            .expect("TooltipLayer must exist");
        assert!(
            widgets_src[layer_start..].contains("background: #050505ee"),
            "the TooltipLayer must paint the dark bubble fill (moved off TooltipBubble)"
        );
    }

    /// INVARIANT: the tooltip globals are DELIBERATELY NOT mirrored by
    /// `copy_bridge_view_state`. Every Slint window owns its own EditorBridge
    /// instance and its own TooltipLayer, so each window's reporters drive that
    /// window's own bubble — mirroring would cross-publish a hover in one window to
    /// every other window's overlay.
    #[test]
    fn tooltip_globals_not_view_synced() {
        let surface_sync_src = include_str!("app/surface_sync.rs");
        let start = surface_sync_src
            .find("fn copy_bridge_view_state")
            .expect("copy_bridge_view_state must exist");
        let body = &surface_sync_src[start..];
        let end = body
            .find("\nfn ")
            .map(|n| start + n)
            .unwrap_or(surface_sync_src.len());
        let body = &surface_sync_src[start..end];
        // Needles assembled at runtime so this test's own source (scanned via
        // include_str! of surface_sync.rs) does not contain the contiguous strings.
        for setter in [
            format!("set_tooltip{}", "_text"),
            format!("set_tooltip{}", "_x"),
            format!("set_tooltip{}", "_y"),
            format!("set_tooltip{}", "_claim"),
        ] {
            assert!(
                !body.contains(&setter),
                "copy_bridge_view_state must NOT mirror per-window tooltip state: `{setter}`"
            );
        }
    }

    /// INVARIANT: popup-menu rows carry no tooltip. PopupWindow surfaces float ABOVE
    /// the window-root TooltipLayer, so a popup row's bubble could never use it, and
    /// repo policy bans popup-row tooltips. MenuActionRow lost its TooltipBubble and
    /// its `tooltip` property, and no call site passes a `tooltip:` argument.
    #[test]
    fn menu_action_rows_have_no_tooltips() {
        let widgets_src = include_str!("../ui/widgets.slint");
        let start = widgets_src
            .find("export component MenuActionRow")
            .expect("MenuActionRow must exist in widgets.slint");
        let rest = &widgets_src[start..];
        let end = rest
            .find("\nexport component")
            .map(|n| start + n)
            .unwrap_or(widgets_src.len());
        let row = &widgets_src[start..end];
        assert!(
            !row.contains("TooltipBubble"),
            "MenuActionRow must not host a TooltipBubble (popups float above the overlay)"
        );
        assert!(
            !row.contains("tooltip"),
            "MenuActionRow must drop its tooltip property entirely"
        );

        // No call site passes a tooltip argument to a MenuActionRow. The tooltip
        // arguments lived only inside `MenuActionRow { … }` blocks; assert none
        // survive in the panels that instantiate menu rows.
        for (name, src) in [
            (
                "hierarchy.slint",
                include_str!("../ui/panels/hierarchy.slint"),
            ),
            ("assets.slint", include_str!("../ui/panels/assets.slint")),
            (
                "inspector.slint",
                include_str!("../ui/panels/inspector.slint"),
            ),
        ] {
            let mut depth = 0i32;
            let mut in_row = false;
            for line in src.lines() {
                if line.contains("MenuActionRow {") && !in_row {
                    in_row = true;
                    depth = 0;
                }
                if in_row {
                    let trimmed = line.trim_start();
                    assert!(
                        !trimmed.starts_with("tooltip:"),
                        "{name} must not pass a tooltip argument to a MenuActionRow"
                    );
                    depth += line.matches('{').count() as i32;
                    depth -= line.matches('}').count() as i32;
                    if depth <= 0 {
                        in_row = false;
                    }
                }
            }
        }
    }
}

/// Headless visual-review harness: renders the full editor chrome through Slint's
/// software renderer and writes a PNG, so the Material-on-Unity restyle can be
/// eyeballed without a display server. Ignored by default because it installs the
/// process-global Slint platform; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_editor_screenshot
#[cfg(test)]
mod screenshot_harness {
    use super::*;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};
    use slint::Color;
    use std::rc::Rc;

    struct SwPlatform {
        window: Rc<MinimalSoftwareWindow>,
    }

    impl Platform for SwPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.window.clone())
        }
    }

    fn s(v: &str) -> slint::SharedString {
        slint::SharedString::from(v)
    }

    fn write_package_test_project(project: &Path, packages: &[&str]) {
        let enabled = packages
            .iter()
            .map(|package| format!("\"{package}\""))
            .collect::<Vec<_>>()
            .join(", ");
        std::fs::write(
            project.join("acacia.toml"),
            format!(
                r#"[project]
name = "screenshot-package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
            ),
        )
        .unwrap();
    }

    fn model<T: Clone + 'static>(items: Vec<T>) -> slint::ModelRc<T> {
        slint::ModelRc::new(slint::VecModel::from(items))
    }

    #[test]
    #[ignore = "installs the global Slint platform; run explicitly to capture a screenshot"]
    fn render_editor_screenshot() {
        const W: u32 = 1320;
        const H: u32 = 860;

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        // set_platform errors if a platform is already installed in this test
        // binary; ignore so the harness is order-independent.
        let _ = slint::platform::set_platform(Box::new(SwPlatform {
            window: window.clone(),
        }));

        let ui = MainWindow::new().expect("construct MainWindow");
        let bridge = ui.global::<EditorBridge>();
        bridge.set_project_name(s("chess"));
        bridge.set_active_tool(1);
        bridge.set_has_selection(true);
        bridge.set_selected_node_id(s("white-king"));
        bridge.set_selected_node_name(s("WhiteKing"));
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_id(s("white-king"));
        bridge.set_inspector_target_name(s("WhiteKing"));
        bridge.set_inspector_target_kind(s(""));
        bridge.set_inspector_target_source(s("World Node"));
        bridge.set_inspector_selection_count(1);
        bridge.set_inspector_target_type(s("node"));
        bridge.set_inspector_can_rename(true);
        bridge.set_inspector_target_enabled(true);
        bridge.set_inspector_locked(false);
        bridge.set_inspector_debug(false);
        bridge.set_can_save(true);
        bridge.set_can_undo(true);
        bridge.set_viewport_status(s("Editor camera  |  persp  |  1 selected"));

        // The dock layout is driven by the real DockState solver below (so the
        // shots show the genuine Unity-style factory layout). Capture the live
        // dock-area size it reports so the solved tree fills the panel region; the
        // initial estimate (window minus menu/toolbar/status chrome) is already
        // close.
        let dock_area = Rc::new(std::cell::Cell::new((W as f32, H as f32 - 94.0)));
        {
            let dock_area = dock_area.clone();
            bridge.on_dock_area_resized(move |w, h| dock_area.set((w, h)));
        }

        let hrow =
            |id: &str, name: &str, depth: i32, sel: bool, idx: i32, kids: bool| HierarchyRow {
                id: s(id),
                name: s(name),
                depth,
                selected: sel,
                index: idx,
                has_children: kids,
                expanded: kids,
                active: true,
                script_count: 0,
                issue_count: 0,
                issue_tooltip: SharedString::new(),
            };
        bridge.set_world_hierarchy_rows(model(vec![
            hrow("0", "Chessboard", 0, false, 0, true),
            hrow("1", "Board", 1, false, 1, false),
            hrow("2", "Pieces", 1, false, 2, true),
            hrow("3", "WhiteKing", 2, true, 3, false),
            hrow("4", "WhiteQueen", 2, false, 4, false),
        ]));

        let header = |group: &str, key: &str| InspectorRow {
            group: s(group),
            editor_kind: s("section-header"),
            field_key: s(key),
            enabled: true,
            array_index: -1,
            ..Default::default()
        };
        let field = |group: &str, name: &str, value: &str, kind: &str, comp: &str| InspectorRow {
            group: s(group),
            name: s(name),
            value: s(value),
            editable: true,
            field_key: s(name),
            component: s(comp),
            editor_kind: s(kind),
            enabled: true,
            array_index: -1,
            ..Default::default()
        };
        let vec_field =
            |group: &str, name: &str, value: &str, kind: &str, key: &str, channels: &[&str]| {
                let mut row = field(group, name, value, kind, "");
                row.field_key = s(key);
                row.value_x = s(channels.first().copied().unwrap_or(""));
                row.value_y = s(channels.get(1).copied().unwrap_or(""));
                row.value_z = s(channels.get(2).copied().unwrap_or(""));
                row.value_w = s(channels.get(3).copied().unwrap_or(""));
                row.field_key_x = s(key);
                row.field_key_y = s(key);
                row.field_key_z = s(key);
                row.field_key_w = s(key);
                row
            };
        // An expanded editable array field: one "array-header" row carrying the
        // element count plus one editable element row per entry (`field[i]`),
        // exercising the inspector's add / move / remove structure-op buttons.
        let array_header = |group: &str, name: &str, key: &str, comp: &str, count: usize| {
            let mut row = field(group, name, &count.to_string(), "array-header", comp);
            row.field_key = s(key);
            row
        };
        let array_vec3 = |group: &str, index: i32, key: &str, comp: &str, channels: &[&str]| {
            let value = channels.join(", ");
            let mut row = vec_field(
                group,
                &format!("[{index}]"),
                &value,
                "vec3",
                &format!("{key}[{index}]"),
                channels,
            );
            row.component = s(comp);
            row.array_index = index;
            row
        };
        bridge.set_inspector_rows(model(vec![
            header("Transform", "transform"),
            vec_field(
                "Transform",
                "Position",
                "0, 0.5, 0",
                "vec3",
                "position",
                &["0", "0.5", "0"],
            ),
            vec_field(
                "Transform",
                "Rotation",
                "0, 0, 0, 1",
                "quat",
                "rotation",
                &["0", "0", "0", "1"],
            ),
            vec_field(
                "Transform",
                "Scale",
                "1, 1, 1",
                "vec3",
                "scale",
                &["1", "1", "1"],
            ),
            header("MeshRenderer3D", "mesh"),
            field(
                "MeshRenderer3D",
                "Cast Shadows",
                "true",
                "bool",
                "MeshRenderer3D",
            ),
            {
                let mut row = vec_field(
                    "MeshRenderer3D",
                    "Tint",
                    "1, 1, 1, 1",
                    "rgba",
                    "tint",
                    &["1", "1", "1", "1"],
                );
                row.component = s("MeshRenderer3D");
                row.swatch_color = Color::from_argb_f32(1.0, 1.0, 1.0, 1.0);
                row
            },
            header("PatrolRoute", "patrol"),
            array_header("PatrolRoute", "Waypoints", "waypoints", "PatrolRoute", 3),
            array_vec3(
                "PatrolRoute",
                0,
                "waypoints",
                "PatrolRoute",
                &["0", "0", "0"],
            ),
            array_vec3(
                "PatrolRoute",
                1,
                "waypoints",
                "PatrolRoute",
                &["2", "0", "1"],
            ),
            array_vec3(
                "PatrolRoute",
                2,
                "waypoints",
                "PatrolRoute",
                &["4", "0", "3"],
            ),
        ]));

        window.set_size(slint::PhysicalSize::new(W, H));
        ui.show().expect("show MainWindow");

        // Write the shots into the worktree at <repo-root>/screenshots (resolved
        // from this crate's manifest dir), not /tmp, so they live in the tree.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../screenshots");
        std::fs::create_dir_all(dir).expect("create screenshots dir");
        let capture = |name: &str| {
            window.window().request_redraw();
            let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
            let stride = buffer.width() as usize;
            let drawn = window.draw_if_needed(|renderer| {
                renderer.render(buffer.make_mut_slice(), stride);
            });
            assert!(drawn, "software renderer did not draw a frame");
            let pixels = buffer.make_mut_slice();
            let mut raw = Vec::with_capacity(pixels.len() * 3);
            for p in pixels.iter() {
                raw.push(p.r);
                raw.push(p.g);
                raw.push(p.b);
            }
            image::RgbImage::from_raw(W, H, raw)
                .expect("pixel buffer -> image")
                .save(format!("{dir}/{name}"))
                .expect("save screenshot png");
        };

        // Seed the lower-dock panels (Project / Console / Profiler) so the real
        // factory layout renders populated.
        bridge.set_folder_rows(model(vec![
            FolderRow {
                path: s(""),
                name: s("Assets"),
                depth: 0,
                asset_count: 4,
                selected: true,
            },
            FolderRow {
                path: s("models"),
                name: s("models"),
                depth: 1,
                asset_count: 2,
                selected: false,
            },
            FolderRow {
                path: s("materials"),
                name: s("materials"),
                depth: 1,
                asset_count: 2,
                selected: false,
            },
        ]));
        bridge.set_asset_child_folder_rows(model(vec![
            FolderRow {
                path: s("models"),
                name: s("models"),
                depth: 1,
                asset_count: 2,
                selected: false,
            },
            FolderRow {
                path: s("materials"),
                name: s("materials"),
                depth: 1,
                asset_count: 2,
                selected: false,
            },
        ]));
        // The synthetic fixtures are non-image assets, so each row shows its
        // per-kind glyph (via `asset_kind_icon`) rather than a thumbnail — the same
        // dispatch production rows use, so the capture exercises the real icons.
        let arow = |id: &str, name: &str, kind: &str, sel: bool| AssetRow {
            id: s(id),
            name: s(name),
            kind: s(kind),
            state: s("ready"),
            path: s(name),
            icon: s(crate::dock::sinks::asset_kind_icon(kind)),
            has_thumbnail: false,
            selected: sel,
            ..Default::default()
        };
        bridge.set_asset_rows(model(vec![
            arow("a", "King.glb", "model", true),
            arow("b", "Queen.glb", "model", false),
            arow("c", "Marble.acaciadata", "material", false),
            arow("d", "Wood.acaciadata", "material", false),
        ]));
        // Show the asset selection strip (name | labels | kind | state | path) so
        // its boxed controls are visible in the captured shot.
        bridge.set_has_asset_selection(true);
        bridge.set_selected_asset_name(s("King.glb"));
        bridge.set_selected_asset_labels(s("piece, white"));
        bridge.set_selected_asset_kind(s("model"));
        bridge.set_selected_asset_state(s("Imported"));
        bridge.set_selected_asset_path(s("assets/models/King.glb"));
        bridge.set_selected_log_index(2);
        bridge.set_selected_log_level(s("Error"));
        bridge.set_selected_log_summary(s("Script 'Mover.cs' failed to compile"));
        bridge.set_selected_log_detail(s("Script 'Mover.cs' failed to compile\nCS0103: The name 'speed' does not exist in the current context"));
        bridge.set_selected_log_source(s("scripts"));
        bridge.set_log_rows(model(vec![
            LogRow {
                index: 0,
                level: s("Info"),
                summary: s("Loaded world 'chess' (33 nodes)"),
                detail: s("Loaded world 'chess' (33 nodes)"),
                source: s("editor"),
                selected: false,
            },
            LogRow {
                index: 1,
                level: s("Warn"),
                summary: s("Material 'Wood' missing normal map"),
                detail: s("Material 'Wood' missing normal map"),
                source: s("import"),
                selected: false,
            },
            LogRow {
                index: 2,
                level: s("Error"),
                summary: s("Script 'Mover.cs' failed to compile"),
                detail: s("Script 'Mover.cs' failed to compile\nCS0103: The name 'speed' does not exist in the current context"),
                source: s("scripts"),
                selected: true,
            },
        ]));
        bridge.set_debugger_rows(model(vec![
            DebuggerRow {
                section: s("Scripts"),
                label: s("Reload state"),
                value: s("Idle"),
                detail: s("No script build or reload is active."),
                severity: s("Info"),
            },
            DebuggerRow {
                section: s("Errors"),
                label: s("scripts"),
                value: s("Script 'Mover.cs' failed to compile"),
                detail: s("Select the Log entry for full compiler diagnostics."),
                severity: s("Error"),
            },
        ]));
        bridge.set_profiler_status(s("Profiling  |  live  |  frame 4127"));
        bridge.set_frame_summary_rows(model(
            (0..64)
                .map(|i| FrameSummaryRow {
                    frame: 4064 + i,
                    height_frac: 0.30 + 0.55 * (((i * 7) % 13) as f32 / 13.0),
                    over_budget: (i % 11) == 0,
                    selected: i == 56,
                })
                .collect(),
        ));
        bridge.set_phase_rows(model(vec![
            PhaseRow {
                name: s("Update"),
                ms_text: s("4.21 ms"),
                frac: 0.62,
            },
            PhaseRow {
                name: s("Render"),
                ms_text: s("2.04 ms"),
                frac: 0.30,
            },
            PhaseRow {
                name: s("Present"),
                ms_text: s("0.55 ms"),
                frac: 0.08,
            },
        ]));
        bridge.set_system_rows(model(vec![
            SystemRow {
                name: s("PhysicsStep"),
                phase: s("Update"),
                ms_text: s("1.83 ms"),
                frac: 0.44,
            },
            SystemRow {
                name: s("TransformPropagate"),
                phase: s("Update"),
                ms_text: s("0.92 ms"),
                frac: 0.22,
            },
            SystemRow {
                name: s("ScriptUpdate"),
                phase: s("Update"),
                ms_text: s("0.71 ms"),
                frac: 0.17,
            },
            SystemRow {
                name: s("CameraCull"),
                phase: s("Render"),
                ms_text: s("0.40 ms"),
                frac: 0.10,
            },
        ]));
        bridge.set_span_rows(model(vec![
            SpanRow {
                name: s("frame"),
                depth: 0,
                ms_text: s("6.80 ms"),
            },
            SpanRow {
                name: s("simulate"),
                depth: 1,
                ms_text: s("4.21 ms"),
            },
            SpanRow {
                name: s("draw"),
                depth: 1,
                ms_text: s("2.04 ms"),
            },
        ]));
        bridge.set_gpu_pass_rows(model(vec![
            GpuPassRow {
                name: s("Shadow"),
                ms_text: s("0.61 ms"),
            },
            GpuPassRow {
                name: s("Opaque"),
                ms_text: s("0.93 ms"),
            },
            GpuPassRow {
                name: s("Post"),
                ms_text: s("0.34 ms"),
            },
        ]));

        // Warm-up draw so the dock area reports its real size via the resize
        // callback, then drive the genuine factory layout through the real dock
        // solver: Hierarchy | (World over Project/Console/Profiler) | Inspector —
        // the same Unity-style arrangement the editor opens with.
        window.window().request_redraw();
        {
            let mut warm = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
            let stride = warm.width() as usize;
            window.draw_if_needed(|renderer| {
                renderer.render(warm.make_mut_slice(), stride);
            });
        }
        let (dock_w, dock_h) = dock_area.get();
        let mut dock = DockState::new();
        dock.set_area(dock_w, dock_h);

        // Default factory layout: Project at the bottom of the centre column.
        dock.push_models(&ui);
        let dock_leaves = bridge.get_dock_leaves();
        assert!(
            slint::Model::row_count(&dock_leaves) > 0,
            "screenshot harness should push dock leaves"
        );
        assert!(
            dock_w >= 1.0 && dock_h >= 1.0,
            "dock area should be nonzero"
        );
        let first_leaf = dock_leaves
            .row_data(0)
            .expect("first dock leaf should be present");
        assert!(
            first_leaf.w >= 1.0 && first_leaf.h >= 1.0,
            "first dock leaf should have a visible rectangle"
        );
        assert!(
            slint::Model::row_count(&first_leaf.tabs) > 0,
            "first dock leaf should contain tabs"
        );
        capture("editor-default-layout.png");

        // Same layout, lower-dock tab flipped to Console then Profiler in place
        // (the bottom leaf is solve-order index 2: Assets / Console / Profiler).
        dock.select_tab(2, 1);
        dock.push_models(&ui);
        capture("editor-console.png");
        dock.select_tab(2, 2);
        dock.push_models(&ui);
        capture("editor-profiler.png");

        // Play mode: Project back at the bottom, Play -> blue Stop, tools dim. Flip
        // the center tab stack to the Game View and pause so the transport strip
        // shows the active Pause toggle and the now-enabled Step button.
        dock.select_tab(2, 0);
        dock.select_tab(1, 1);
        bridge.set_is_playing(true);
        bridge.set_is_paused(true);
        dock.push_models(&ui);
        capture("editor-play-mode.png");

        // Asset inspection: flip the inspector target to a material asset and seed
        // the editable "Material" section editor-core emits (color/text/vec2/
        // asset/bool rows, empty component, no section prefix on field-key). This
        // captures the asset path through the same dock/layout machinery so the
        // editable widgets can be eyeballed; the rows route their commits to
        // `edit-asset-field` because `inspector-target-type == "asset"`.
        bridge.set_is_playing(false);
        bridge.set_is_paused(false);
        dock.select_tab(1, 0);
        bridge.set_inspector_target_id(s("mat-marble"));
        bridge.set_inspector_target_name(s("Marble"));
        bridge.set_inspector_target_kind(s("material"));
        bridge.set_inspector_target_icon(s(crate::dock::sinks::asset_kind_icon("material")));
        bridge.set_inspector_target_source(s("Asset"));
        bridge.set_inspector_target_type(s("asset"));
        bridge.set_inspector_selection_count(1);
        bridge.set_inspector_can_rename(false);
        bridge.set_inspector_has_enabled_toggle(false);
        let mat_field = |name: &str, key: &str, value: &str, kind: &str| InspectorRow {
            group: s("Material"),
            name: s(name),
            value: s(value),
            editable: true,
            field_key: s(key),
            component: s(""),
            editor_kind: s(kind),
            enabled: true,
            array_index: -1,
            ..Default::default()
        };
        let mat_color = |name: &str, key: &str, channels: [f32; 4]| {
            let value = format!(
                "{}, {}, {}, {}",
                channels[0], channels[1], channels[2], channels[3]
            );
            let mut row = mat_field(name, key, &value, "rgba");
            row.value_x = s(&channels[0].to_string());
            row.value_y = s(&channels[1].to_string());
            row.value_z = s(&channels[2].to_string());
            row.value_w = s(&channels[3].to_string());
            row.field_key_x = s(key);
            row.field_key_y = s(key);
            row.field_key_z = s(key);
            row.field_key_w = s(key);
            row.swatch_color =
                Color::from_argb_f32(channels[3], channels[0], channels[1], channels[2]);
            row
        };
        let mut tiling = mat_field("Tiling", "tiling", "1, 1", "vec2");
        tiling.value_x = s("1");
        tiling.value_y = s("1");
        bridge.set_inspector_rows(model(vec![
            header("Material", "material"),
            mat_color("Base Color", "base_color", [0.8, 0.2, 0.2, 1.0]),
            mat_field("Metallic", "metallic", "0.5", "text"),
            mat_field("Roughness", "roughness", "0.3", "text"),
            tiling,
            mat_field("Alpha Mode", "alpha_mode", "Opaque", "text"),
            mat_field("Albedo Texture", "albedo_texture", "Marble.png", "asset"),
            mat_field("Double Sided", "double_sided", "false", "bool"),
        ]));
        dock.push_models(&ui);
        capture("editor-material-inspector.png");

        // Project settings inspection: flip the inspector to the project-settings
        // target (empty id, "Project Settings" header) and seed one section per
        // category with the widget kinds settings rows use (vec3, text, bool,
        // enum). Field keys are category-qualified, component empty, editable, so
        // the rows route their commits to `edit-project-setting` because
        // `inspector-target-type == "project-settings"`.
        bridge.set_inspector_target_id(s(""));
        bridge.set_inspector_target_name(s("Project Settings"));
        bridge.set_inspector_target_kind(s(""));
        bridge.set_inspector_target_source(s("Project"));
        bridge.set_inspector_target_type(s("project-settings"));
        bridge.set_inspector_selection_count(0);
        bridge.set_inspector_can_rename(false);
        bridge.set_inspector_has_enabled_toggle(false);
        let set_field =
            |group: &str, name: &str, key: &str, value: &str, kind: &str| InspectorRow {
                group: s(group),
                name: s(name),
                value: s(value),
                editable: true,
                field_key: s(key),
                component: s(""),
                editor_kind: s(kind),
                enabled: true,
                array_index: -1,
                ..Default::default()
            };
        let set_enum = |group: &str, name: &str, key: &str, value: &str, variants: &[&str]| {
            let mut row = set_field(group, name, key, value, "enum");
            row.variants = model(variants.iter().map(|v| s(v)).collect());
            row
        };
        let mut gravity = set_field(
            "Physics",
            "Gravity",
            "physics/gravity",
            "0, -9.81, 0",
            "vec3",
        );
        gravity.value_x = s("0");
        gravity.value_y = s("-9.81");
        gravity.value_z = s("0");
        bridge.set_inspector_rows(model(vec![
            header("Player", "player"),
            set_field(
                "Player",
                "Default Width",
                "player/default_width",
                "1600",
                "text",
            ),
            set_field(
                "Player",
                "Default Height",
                "player/default_height",
                "900",
                "text",
            ),
            set_enum(
                "Player",
                "Fullscreen Mode",
                "player/fullscreen_mode",
                "Windowed",
                &["Windowed", "Fullscreen", "Borderless"],
            ),
            header("Physics", "physics"),
            gravity,
            set_field(
                "Physics",
                "Fixed Timestep",
                "physics/fixed_timestep",
                "0.0167",
                "text",
            ),
            set_field(
                "Physics",
                "CCD Enabled",
                "physics/ccd_enabled",
                "true",
                "bool",
            ),
            header("Audio Mixer", "audio_mixer"),
            set_field(
                "Audio Mixer",
                "Master Volume",
                "audio_mixer/master_volume",
                "1.0",
                "text",
            ),
        ]));
        dock.push_models(&ui);
        capture("editor-project-settings-inspector.png");
    }

    /// Renders the docked Build panel through the software renderer and writes a
    /// PNG, so the package-filtered platform dropdown can be eyeballed without a
    /// display. Also asserts the bridge round-trip: only enabled platform packages
    /// surface as targets.
    /// Ignored like its sibling; run it explicitly:
    ///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_build_panel_screenshot
    #[test]
    #[ignore = "installs the global Slint platform; run explicitly to capture a screenshot"]
    fn render_build_panel_screenshot() {
        const W: u32 = 1320;
        const H: u32 = 860;

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let _ = slint::platform::set_platform(Box::new(SwPlatform {
            window: window.clone(),
        }));

        let ui = MainWindow::new().expect("construct MainWindow");
        let bridge = ui.global::<EditorBridge>();
        bridge.set_project_name(s("chess"));
        let dock_area = Rc::new(std::cell::Cell::new((W as f32, H as f32 - 94.0)));
        {
            let dock_area = dock_area.clone();
            bridge.on_dock_area_resized(move |w, h| dock_area.set((w, h)));
        }

        let project = tempfile::tempdir().unwrap();
        write_package_test_project(
            project.path(),
            &[
                "acacia-platform-macos",
                "acacia-platform-android",
                "acacia-platform-ios-sim",
            ],
        );

        // Seed the dropdown exactly as the shell does at startup, then select the
        // docked Build panel so the capture shows the live ComboField.
        sync_build_targets_for_project(&bridge, project.path());

        assert_eq!(bridge.get_build_targets().row_count(), 3);

        window.set_size(slint::PhysicalSize::new(W, H));
        ui.show().expect("show MainWindow");
        window.window().request_redraw();
        {
            let mut warm = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
            let stride = warm.width() as usize;
            window.draw_if_needed(|renderer| {
                renderer.render(warm.make_mut_slice(), stride);
            });
        }
        let (dock_w, dock_h) = dock_area.get();
        let mut dock = DockState::new();
        dock.set_area(dock_w, dock_h);
        assert!(dock.select_panel(crate::dock::registry::BUILD));
        dock.push_models(&ui);

        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../screenshots");
        std::fs::create_dir_all(dir).expect("create screenshots dir");
        window.window().request_redraw();
        let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W, H);
        let stride = buffer.width() as usize;
        let drawn = window.draw_if_needed(|renderer| {
            renderer.render(buffer.make_mut_slice(), stride);
        });
        assert!(drawn, "software renderer did not draw a frame");
        let pixels = buffer.make_mut_slice();
        let mut raw = Vec::with_capacity(pixels.len() * 3);
        for p in pixels.iter() {
            raw.push(p.r);
            raw.push(p.g);
            raw.push(p.b);
        }
        image::RgbImage::from_raw(W, H, raw)
            .expect("pixel buffer -> image")
            .save(format!("{dir}/build-dialog.png"))
            .expect("save screenshot png");
    }
}

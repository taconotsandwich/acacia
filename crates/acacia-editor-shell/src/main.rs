use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine as _;

use acacia_console::{CommandResult, ConsoleTracingLayer, LogCollector, LogEntry, LogLevel};
use acacia_editor::asset_tree::{asset_parent_folder, immediate_child_folder, join_asset_folder};
use acacia_editor::host::{overlay_live_transforms, EditorHost};
use acacia_editor::play::PlayModeBackend;
use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};
use acacia_editor::protocol;
use acacia_editor::recent::LauncherService;
use acacia_editor::service::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId, EditorJobKind,
    EditorJobStatus, EditorRefreshHint, EditorService,
};
use acacia_editor::settings_fields::SettingsCategory;
use acacia_editor::state::{
    AssetEntry, ComponentArrayOp, ConsoleEntry, DropPosition, EditorPanelSnapshot, SectionKind,
};
use acacia_node::NodeFile;
use glam::Vec3;
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc,
    SharedString, VecModel,
};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use acacia_editor_manifest::build_builtin_manifest;
use acacia_editor_runtime::RuntimePlayBackend;
mod control;
mod dock;
mod new_project;
mod node_presets;
mod thumbnails;
mod viewport_world;
use thumbnails::ThumbnailCache;
// `viewport.rs` is shared verbatim with `tests/viewport_render.rs`.
mod viewport;
use acacia_gizmos::GizmoTool;
use dock::bind::DockState;
use viewport::{TransformValues, ViewportDebugStats, ViewportRenderer};

slint::include_modules!();

thread_local! {
    /// Shell-side thumbnail cache for the asset browser. Lives on the UI thread
    /// (it holds non-`Send` `slint::Image`s) and is consulted by the panel sink
    /// layer while building the asset grid; threading it explicitly through every
    /// action closure would be noise, so the single-threaded shell reaches it
    /// here at each sync seam.
    static THUMBS: ThumbnailCache = ThumbnailCache::default();
}

thread_local! {
    static FLOATING_WINDOWS: RefCell<Vec<FloatingPanelWindow>> = RefCell::new(Vec::new());
}

thread_local! {
    /// Handles the inspector->viewport reflect loop reaches at the `run_command`
    /// seam: after an edit produces an `EditorRefreshHint::World`, the edited
    /// world is re-serialized and reloaded into the live renderer so the viewport
    /// reflects the change. Set once at startup; like THUMBS, threading the
    /// renderer through every action closure would be noise on the single-threaded
    /// shell. `playing` suppresses the reflect while play mode owns the viewport.
    static REFLECT: RefCell<Option<ReflectHandles>> = RefCell::new(None);
}

/// Shared handles the reflect loop borrows on the UI thread. Stored behind
/// `REFLECT` so `run_command` can reach the live renderer without threading it
/// through ~30 action closures.
struct ReflectHandles {
    renderer: Rc<RefCell<ViewportRenderer>>,
    play_renderer: Rc<RefCell<ViewportRenderer>>,
    playing: Rc<RefCell<bool>>,
    viewport_frame_requests: Rc<RefCell<u8>>,
    play_view_frame_requests: Rc<RefCell<u8>>,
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
    playing: Rc<RefCell<bool>>,
    paused: Rc<RefCell<bool>>,
    play_backend: Rc<RefCell<RuntimePlayBackend>>,
    play_view_frame_requests: Rc<RefCell<u8>>,
    project_root: Rc<PathBuf>,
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
const PLAY_VIEW_16_9_WIDTH: u32 = 1280;
const PLAY_VIEW_16_9_HEIGHT: u32 = 720;
const PLAY_VIEW_4_3_WIDTH: u32 = 1024;
const PLAY_VIEW_4_3_HEIGHT: u32 = 768;
const MAX_VIEWPORT_DEVICE_SIZE: u32 = 4096;
const EDITOR_VIEWPORT_FRAME_INTERVAL_MS: u64 = 33;
const VIEWPORT_SINGLE_FRAME_REQUEST: u8 = 1;
const VIEWPORT_SETTLE_FRAME_REQUESTS: u8 = 8;

/// Outcome of a background Build Scripts job, sent from the build thread back to
/// the UI thread over an `mpsc` channel and drained by the viewport timer. All
/// fields are `Send` (the editor types involved carry no `Rc`/raw pointers), so
/// the closure that produces this can run off-thread; the timer applies it via
/// `EditorService::apply_script_build_result` and resolves the job.
enum BuildScriptsCompletion {
    Success {
        job_id: EditorJobId,
        outcome: BuildOutcome,
    },
    Failure {
        job_id: EditorJobId,
        error: EditorProjectError,
    },
    /// The build was cancelled (the user clicked Cancel in the Tasks panel and
    /// the live `dotnet` process was killed). The job has *already* been flipped
    /// to `Cancelled` on the UI thread by the cancel handler, so the timer drain
    /// only needs to log + clear the building flag — it must NOT apply a result
    /// over the already-terminal job. See the drain's race guard.
    Cancelled { job_id: EditorJobId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ViewportSurfaceMetrics {
    device_width: u32,
    device_height: u32,
}

impl ViewportSurfaceMetrics {
    fn from_logical(logical_width: f32, logical_height: f32, scale_factor: f32) -> Option<Self> {
        if logical_width < 1.0 || logical_height < 1.0 {
            return None;
        }
        let scale = scale_factor.max(1.0e-3);
        Some(Self {
            device_width: ((logical_width * scale).round() as i64)
                .clamp(1, MAX_VIEWPORT_DEVICE_SIZE as i64) as u32,
            device_height: ((logical_height * scale).round() as i64)
                .clamp(1, MAX_VIEWPORT_DEVICE_SIZE as i64) as u32,
        })
    }

    fn size(self) -> (u32, u32) {
        (self.device_width, self.device_height)
    }
}

/// Map a pointer position in panel-logical pixels to render-buffer pixel
/// coordinates. The viewport panels draw the buffer with `image-fit: contain`,
/// so the buffer is scaled uniformly to fill the panel (in device pixels) and
/// centered; inverting that also undoes the HiDPI logical-to-device scale that
/// `ViewportSurfaceMetrics::from_logical` applies to the buffer. For the world
/// viewport the buffer tracks the panel size, so this reduces to multiplying
/// by the window scale factor; for the play view's forced-aspect modes it also
/// removes the letterbox offsets.
fn panel_point_to_buffer_px(
    panel_logical_width: f32,
    panel_logical_height: f32,
    scale_factor: f32,
    buffer_width: u32,
    buffer_height: u32,
    x: f32,
    y: f32,
) -> (f32, f32) {
    let buffer_w = buffer_width.max(1) as f32;
    let buffer_h = buffer_height.max(1) as f32;
    let scale = scale_factor.max(1.0e-3);
    let panel_w = (panel_logical_width * scale).max(1.0);
    let panel_h = (panel_logical_height * scale).max(1.0);
    let fit = (panel_w / buffer_w).min(panel_h / buffer_h);
    let offset_x = (panel_w - buffer_w * fit) / 2.0;
    let offset_y = (panel_h - buffer_h * fit) / 2.0;
    ((x * scale - offset_x) / fit, (y * scale - offset_y) / fit)
}

/// Map a pointer position on the play-view panel to the play render buffer's
/// pixel space — the coordinate system `set_viewport_size` reports to gameplay
/// as the screen size. Falls back to the raw position when the panel has no
/// usable size yet.
fn play_view_point_to_buffer_px(window: &MainWindow, x: f32, y: f32) -> (f32, f32) {
    let bridge = window.global::<EditorBridge>();
    let scale = window.window().scale_factor();
    let panel_w = bridge.get_play_view_px_width();
    let panel_h = bridge.get_play_view_px_height();
    let surface = ViewportSurfaceMetrics::from_logical(panel_w, panel_h, scale);
    match play_view_render_metrics_for_aspect(bridge.get_play_view_aspect(), surface) {
        Some(buffer) => panel_point_to_buffer_px(
            panel_w,
            panel_h,
            scale,
            buffer.device_width,
            buffer.device_height,
            x,
            y,
        ),
        None => (x, y),
    }
}

fn play_view_render_metrics(
    window: &MainWindow,
    visible_surface: Option<ViewportSurfaceMetrics>,
) -> Option<ViewportSurfaceMetrics> {
    let bridge = window.global::<EditorBridge>();
    play_view_render_metrics_for_aspect(bridge.get_play_view_aspect(), visible_surface)
}

fn play_view_render_metrics_for_aspect(
    aspect_mode: i32,
    visible_surface: Option<ViewportSurfaceMetrics>,
) -> Option<ViewportSurfaceMetrics> {
    visible_surface?;
    match aspect_mode {
        1 => Some(ViewportSurfaceMetrics {
            device_width: PLAY_VIEW_16_9_WIDTH,
            device_height: PLAY_VIEW_16_9_HEIGHT,
        }),
        2 => Some(ViewportSurfaceMetrics {
            device_width: PLAY_VIEW_4_3_WIDTH,
            device_height: PLAY_VIEW_4_3_HEIGHT,
        }),
        _ => visible_surface,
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

/// Whether the render timer should step the runtime this tick: play mode is
/// active and not paused. Pausing simply withholds the step (the backend has no
/// pause concept), so this gate is the only thing that distinguishes running from
/// paused in the timer.
fn play_should_step(playing: bool, paused: bool) -> bool {
    playing && !paused
}

/// Whether a single Step request may advance one frame: play mode must be active
/// AND paused. Stepping while running would race the timer's own per-tick step.
fn play_can_step_one(playing: bool, paused: bool) -> bool {
    playing && paused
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
        let scripted = snapshot
            .scene_nodes
            .iter()
            .find(|node| !node.scripts.is_empty());
        if requires_script_node && scripted.is_none() {
            return Err(smoke_error(
                "Browser Quest should expose at least one scripted world node",
            ));
        }
        let node = scripted
            .or_else(|| snapshot.scene_nodes.iter().find(|node| node.name != "Root"))
            .or_else(|| snapshot.scene_nodes.first())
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    let smoke_mode =
        std::env::var_os("ACACIA_EDITOR_SHELL_SMOKE").is_some_and(|value| value == "1");
    let host = Rc::new(RefCell::new(build_startup_host(
        &startup_project_root,
        smoke_mode,
    )?));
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
    sync_all_surfaces(&window, &snapshot);

    if smoke_mode {
        // Smoke mode: prove the snapshot-to-panel wiring and the engine render
        // path end-to-end without opening a window.
        println!(
            "acacia-editor-shell smoke: project=\"{project}\" hierarchy_rows={hierarchy} \
             assets={assets} console={console} inspector_rows={inspector}",
            project = snapshot.project_name,
            hierarchy = snapshot.scene_nodes.len(),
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
        let Some(scene) = load_initial_world(&host).map_err(|err| {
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
        renderer.set_world(&scene).map_err(|err| {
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
    let play_renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    // Point the viewport at the project's mesh import cache so scenes render real
    // imported geometry. Missing meshes remain missing rather than being replaced
    // with editor stand-ins.
    {
        let mut r = renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                // Missing built runtime data is the normal state of a project
                // that has never been built; the message already names the
                // remedy, so report it as info rather than an error.
                push_console_info(&window, &host, err, "viewport");
            }
        }
    }
    {
        let mut r = play_renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_console_info(&window, &host, err, "play view");
            }
        }
    }
    match load_initial_world(&host) {
        Ok(Some(scene)) => {
            if let Err(err) = renderer.borrow_mut().set_world(&scene) {
                push_console_error(
                    &window,
                    &host,
                    format!("viewport world load failed: {err}"),
                    "viewport",
                );
            }
            if let Err(err) = play_renderer.borrow_mut().reload_runtime_world(&scene) {
                push_console_error(
                    &window,
                    &host,
                    format!("play view world load failed: {err}"),
                    "play view",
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
    // Shared pause flag: only meaningful while `playing`. The render timer reads it
    // and skips `backend.step(1)` while paused (the backend has no pause concept --
    // not stepping IS pausing). The Step button advances exactly one frame. Reset
    // to false whenever play mode is entered, exited, or the session dies.
    let paused = Rc::new(RefCell::new(false));
    let play_backend = Rc::new(RefCell::new(RuntimePlayBackend::new()));
    let viewport_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let play_view_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));

    // Register the reflect handles so `run_command` can push edited scenes into
    // the live viewport (the inspector->viewport reflect loop).
    REFLECT.with(|cell| {
        *cell.borrow_mut() = Some(ReflectHandles {
            renderer: Rc::clone(&renderer),
            play_renderer: Rc::clone(&play_renderer),
            playing: Rc::clone(&playing),
            viewport_frame_requests: Rc::clone(&viewport_frame_requests),
            play_view_frame_requests: Rc::clone(&play_view_frame_requests),
        });
    });

    // Build-scripts completion channel: the on_build_scripts handler spawns a
    // thread that sends its result here; the viewport timer drains the receiver
    // each tick and applies the outcome on the UI thread (see the timer closure).
    let (build_tx, build_rx) = std::sync::mpsc::channel::<BuildScriptsCompletion>();

    // The currently-running Build Scripts job and its cancel handle, or `None`
    // when no build is in flight. Only one build runs at a time (the
    // `has_active_build_scripts_job` guard enforces this), so a single slot
    // suffices. The build handler fills it, the cancel handler reads it to kill
    // the live `dotnet`, and the timer drain clears it once the build settles.
    let active_build: Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>> =
        Rc::new(RefCell::new(None));

    wire_actions(
        &window,
        &host,
        &project_root,
        &launcher,
        &renderer,
        &play_renderer,
        &profiler_ui,
        &play_backend,
        &playing,
        &paused,
        &viewport_frame_requests,
        &play_view_frame_requests,
        build_tx,
        &active_build,
    );

    // Seed the File menu's Recent Projects rows from the persisted list (the
    // startup project was just registered above, so it appears first).
    refresh_recent_project_rows(&window, &launcher);

    // Dock layout state, kept in its own cell so a dock mutation never needs the
    // host borrow. Seed an initial solve so the first frame has positioned
    // panels; the dock area's `changed` callbacks correct it to the real size on
    // the first layout pass.
    let dock = Rc::new(RefCell::new(DockState::new()));
    wire_dock(&window, &dock, &host);
    {
        let mut state = dock.borrow_mut();
        // Restore any saved layout for this project before the first solve.
        if let Some(open_project_root) = loaded_project_root(&host) {
            state.bind_project(open_project_root);
        }
        state.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
        state.push_models(&window);
    }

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
            let play_renderer = Rc::clone(&play_renderer);
            let dock = Rc::clone(&dock);
            let input = Rc::clone(&input);
            let profiler_ui = Rc::clone(&profiler_ui);
            let playing = Rc::clone(&playing);
            let paused = Rc::clone(&paused);
            let play_backend = Rc::clone(&play_backend);
            let host = Rc::clone(&host);
            let viewport_frame_requests = Rc::clone(&viewport_frame_requests);
            let play_view_frame_requests = Rc::clone(&play_view_frame_requests);
            let active_build = Rc::clone(&active_build);
            // Moved (not cloned): this timer is the sole drain of the build channel.
            let build_rx = build_rx;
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
                let (world_view_visible, play_view_visible, profiler_visible) = {
                    let dock = dock.borrow();
                    (
                        dock.is_world_view_visible(),
                        dock.is_play_view_visible(),
                        dock.is_profiler_visible(),
                    )
                };
                let profiler_drives_render = {
                    let ui = profiler_ui.borrow();
                    profiler_visible && ui.enabled && ui.follow_live
                };
                let mut playing_now = *playing.borrow();
                // While paused, play mode is still active but the simulation is
                // held: we don't step and we don't drive the viewports
                // continuously (the last frame stays put). A Step request bumps the
                // frame-request counters to present a single advanced frame.
                let paused_now = playing_now && *paused.borrow();
                let stepping = play_should_step(playing_now, paused_now);
                let fly_dir = input.borrow().fly_dir();
                let camera_flying = world_view_visible && fly_dir != Vec3::ZERO;
                let world_content_pending = world_view_visible
                    && viewport_needs_startup_render(&renderer.borrow().debug_stats());
                let play_content_pending = play_view_visible
                    && viewport_needs_startup_render(&play_renderer.borrow().debug_stats());
                let drive_world_continuously = (stepping && world_view_visible)
                    || profiler_drives_render
                    || camera_flying
                    || world_content_pending;
                let drive_play_continuously =
                    (stepping && play_view_visible) || play_content_pending;

                let scale = window.window().scale_factor();
                let (world_w_log, world_h_log) = viewport_size_from_surfaces(&window);
                let (play_w_log, play_h_log) = play_view_size_from_surfaces(&window);
                let world_surface =
                    ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
                let play_surface =
                    ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
                let play_render_surface = play_view_render_metrics(&window, play_surface);

                let mut play_error: Option<String> = None;
                let mut world_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
                let mut play_frame_to_sync: Option<(Vec<u8>, u32, u32)> = None;
                let mut play_camera_status: Option<String> = None;
                let mut renderer_advanced = false;
                let mut live_scene: Option<NodeFile> = None;

                // Step the runtime one fixed frame per tick while play mode is
                // running AND not paused -- the backend has no pause concept, so
                // simply not calling `step` holds the simulation. While paused the
                // last live frame stays loaded in the renderers and is re-presented
                // (see the renderer blocks below); we skip only the step here, not
                // the rest of the tick (log drain, dead-session check, profiler).
                if stepping && (world_view_visible || play_view_visible) {
                    let (stepped_scene, step_error) = step_play_world(
                        &window,
                        &host,
                        &play_backend,
                        &playing,
                        &paused,
                        play_render_surface,
                    );
                    live_scene = stepped_scene;
                    play_error = step_error;
                    // `step_play_world` drops play mode if the session died.
                    playing_now = *playing.borrow();
                }

                {
                    let mut r = renderer.borrow_mut();
                    let mut size_changed = false;

                    // Match the offscreen target to the visible viewport panel, in
                    // device pixels. A resize requests one fresh frame; the previous
                    // frame is scaled into the new buffer until readback completes.
                    if let Some((dw, dh)) = world_surface
                        .map(ViewportSurfaceMetrics::size)
                        .filter(|_| world_view_visible)
                    {
                        if dw != r.width() || dh != r.height() {
                            r.resize(dw, dh);
                            size_changed = true;
                            request_viewport_frames(
                                &viewport_frame_requests,
                                VIEWPORT_SINGLE_FRAME_REQUEST,
                            );
                        }
                    }

                    let pending_readback = r.has_pending_readback();
                    let steady_edit_mode = !drive_world_continuously;
                    if world_view_visible && pending_readback && steady_edit_mode {
                        if let Some(bytes) = r.poll_pending_frame() {
                            world_frame_to_sync = Some((bytes, r.width(), r.height()));
                            renderer_advanced = true;
                        }
                    } else {
                        let requested_frames = *viewport_frame_requests.borrow();
                        let should_render = drive_world_continuously
                            || (world_view_visible && (requested_frames > 0 || size_changed));
                        if should_render {
                            if let Some(scene) = live_scene.as_ref() {
                                if let Err(err) = r.reload_world(scene) {
                                    play_error = Some(format!("play world reload failed: {err}"));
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
                            if world_view_visible {
                                world_frame_to_sync = Some((bytes, r.width(), r.height()));
                            }
                            renderer_advanced = true;
                        }
                    }
                }
                {
                    let mut r = play_renderer.borrow_mut();
                    let mut size_changed = false;

                    if let Some((dw, dh)) = play_render_surface
                        .map(ViewportSurfaceMetrics::size)
                        .filter(|_| play_view_visible)
                    {
                        if dw != r.width() || dh != r.height() {
                            r.resize(dw, dh);
                            size_changed = true;
                            request_viewport_frames(
                                &play_view_frame_requests,
                                VIEWPORT_SINGLE_FRAME_REQUEST,
                            );
                        }
                    }

                    let pending_readback = r.has_pending_readback();
                    let steady_edit_mode = !drive_play_continuously;
                    if play_view_visible && pending_readback && steady_edit_mode {
                        if let Some(bytes) = r.poll_pending_frame() {
                            play_frame_to_sync = Some((bytes, r.width(), r.height()));
                            play_camera_status = Some(r.runtime_camera_status());
                            renderer_advanced = true;
                        }
                    } else {
                        let requested_frames = *play_view_frame_requests.borrow();
                        let should_render = drive_play_continuously
                            || (play_view_visible && (requested_frames > 0 || size_changed));
                        if should_render {
                            if let Some(scene) = live_scene.as_ref() {
                                if let Err(err) = r.reload_runtime_world(scene) {
                                    play_error = Some(format!("play view reload failed: {err}"));
                                }
                            } else if !playing_now {
                                match host.borrow().service().to_node_file() {
                                    Ok(scene) => {
                                        if let Err(err) = r.reload_runtime_world(&scene) {
                                            play_error =
                                                Some(format!("play view reload failed: {err}"));
                                        }
                                    }
                                    Err(err) => {
                                        play_error =
                                            Some(format!("play view serialize failed: {err}"));
                                    }
                                }
                            }

                            if !drive_play_continuously {
                                let mut requests = play_view_frame_requests.borrow_mut();
                                if *requests > 0 {
                                    *requests -= 1;
                                }
                            }

                            let bytes = r.render_runtime();
                            play_camera_status = Some(r.runtime_camera_status());
                            if play_view_visible {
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
                if let Some((bytes, w, h)) = world_frame_to_sync {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &bytes, w, h,
                    );
                    sync_viewport_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
                }
                if let Some((bytes, w, h)) = play_frame_to_sync {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &bytes, w, h,
                    );
                    sync_play_view_frame_surfaces(&window, slint::Image::from_rgba8(buffer));
                }
                if let Some(status) = play_camera_status {
                    sync_play_view_camera_status_surfaces(&window, status);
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
                // gone) and logged "Script build cancelled." So before applying a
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
                    let mut host = host.borrow_mut();
                    let service = host.service_mut();
                    let completion_job_id = match &completion {
                        BuildScriptsCompletion::Success { job_id, .. }
                        | BuildScriptsCompletion::Failure { job_id, .. }
                        | BuildScriptsCompletion::Cancelled { job_id } => *job_id,
                    };
                    let already_cancelled = service.jobs().iter().any(|job| {
                        job.id == completion_job_id && job.status == EditorJobStatus::Cancelled
                    });
                    match completion {
                        // The user cancelled, or a result raced in after the
                        // cancel already flipped the job: leave the job terminal,
                        // apply nothing.
                        BuildScriptsCompletion::Cancelled { .. } => {}
                        _ if already_cancelled => {}
                        BuildScriptsCompletion::Success { job_id, outcome } => {
                            service.apply_script_build_result(Ok(outcome));
                            service.complete_job(job_id, "C# scripts built.");
                        }
                        BuildScriptsCompletion::Failure { job_id, error } => {
                            let kind = service
                                .apply_script_build_result(Err(error))
                                .error_kind
                                .unwrap_or(EditorCommandErrorKind::ExternalTool);
                            service.fail_job(job_id, kind, "Script build failed.");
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
                playing: Rc::clone(&playing),
                paused: Rc::clone(&paused),
                play_backend: Rc::clone(&play_backend),
                play_view_frame_requests: Rc::clone(&play_view_frame_requests),
                project_root: Rc::clone(&project_root),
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
    window.run()?;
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

/// Map an engine log entry to an editor console entry. The log category (the
/// `tracing` target) becomes the console source.
fn log_entry_to_console(entry: &LogEntry) -> ConsoleEntry {
    let message = entry.message.to_string();
    let source = entry.category.to_string();
    match entry.level {
        LogLevel::Warning => ConsoleEntry::warn(message, source),
        LogLevel::Error | LogLevel::Assert => ConsoleEntry::error(message, source),
        LogLevel::Verbose | LogLevel::Log => ConsoleEntry::info(message, source),
    }
}

/// Rebuild the console panel from the host's current console entries (a
/// `Console`-only refresh). Used after draining engine logs or pushing command
/// output, both of which append to the same console model.
fn sync_all_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    park_text_focus_before_target_change(window, snapshot);
    THUMBS.with(|thumbs| {
        dock::sinks::sync_all(window, snapshot, thumbs);
        sync_floating_view_state(window);
        FLOATING_WINDOWS.with(|cell| {
            for floating in cell.borrow().iter() {
                dock::sinks::sync_all(floating, snapshot, thumbs);
            }
        });
    });
    set_main_window_document_edited(window, snapshot.is_world_dirty);
}

/// Blur any focused text field before a refresh swaps the inspector to a
/// different target. Same-length inspector refreshes reuse the row delegates in
/// place (see `set_inspector_rows_preserving`), so a field left focused across a
/// target swap keeps its typed text and `user-edited` flag while the row data —
/// and the bridge `inspector-target-id` that field commits resolve against —
/// move to the new target underneath it (live-found on browser-quest: an
/// asset's "axe" kind string offered to a node's Sort Layer). The park keeps
/// the swap from inheriting a live edit: the phantom caret disappears and the
/// root scope's `changed has-focus` clears the shared `text-input-focused`
/// gate, re-arming the menu shortcuts.
///
/// What the park can NOT do is direct where the in-flight edit goes: Slint runs
/// `changed has-focus` deferred in the event loop, so the field's blur callback
/// fires only AFTER this refresh has installed the new target — every live
/// property it reads names the new target by then. The blur commit is therefore
/// identity-stamped in the field widgets themselves (`commit-stamp` captured at
/// typing time, see FlatField in widgets.slint): a stale commit is dropped, so
/// a target swap discards an uncommitted edit rather than misdirecting it.
fn park_text_focus_before_target_change(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    let bridge = window.global::<EditorBridge>();
    if !bridge.get_text_input_focused() {
        return;
    }
    if bridge.get_inspector_target_id().as_str() == snapshot.inspector_target_id
        && bridge.get_inspector_target_type().as_str() == snapshot.inspector_target_type
    {
        return;
    }
    // The focused field may live in any window (main or a floating panel), and
    // window focus is per-window in Slint: park them all so the owning window's
    // field blurs now. The non-owning windows just re-arm their shortcut roots.
    window.invoke_give_root_focus();
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating.invoke_give_root_focus();
        }
    });
}

fn sync_hints_surfaces(
    window: &MainWindow,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
) {
    if hints.iter().any(|hint| {
        matches!(
            hint,
            EditorRefreshHint::Inspector | EditorRefreshHint::Assets
        )
    }) {
        park_text_focus_before_target_change(window, snapshot);
    }
    THUMBS.with(|thumbs| {
        dock::sinks::sync_hints(window, snapshot, hints, thumbs);
        sync_floating_view_state(window);
        FLOATING_WINDOWS.with(|cell| {
            for floating in cell.borrow().iter() {
                dock::sinks::sync_hints(floating, snapshot, hints, thumbs);
            }
        });
    });
    set_main_window_document_edited(window, snapshot.is_world_dirty);
}

fn sync_hierarchy_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    dock::sinks::sync_hierarchy(window, snapshot);
    sync_floating_view_state(window);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            dock::sinks::sync_hierarchy(floating, snapshot);
        }
    });
}

fn sync_inspector_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    dock::sinks::sync_inspector(window, snapshot);
    sync_floating_view_state(window);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            dock::sinks::sync_inspector(floating, snapshot);
        }
    });
}

fn sync_profiler_surfaces(
    window: &MainWindow,
    snapshot: &acacia_profiler::ProfilerSnapshot,
    follow_live: bool,
    enabled: bool,
) {
    dock::sinks::sync_profiler(window, snapshot, follow_live, enabled);
    sync_floating_view_state(window);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            dock::sinks::sync_profiler(floating, snapshot, follow_live, enabled);
        }
    });
}

fn sync_floating_view_state(window: &MainWindow) {
    let source = window.global::<EditorBridge>();
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            let target = floating.global::<EditorBridge>();
            copy_bridge_view_state(&source, &target);
        }
    });
}

fn copy_bridge_view_state(source: &EditorBridge<'_>, target: &EditorBridge<'_>) {
    target.set_hierarchy_filter(source.get_hierarchy_filter());
    target.set_hierarchy_collapsed(source.get_hierarchy_collapsed());
    target.set_hierarchy_selected_ids(source.get_hierarchy_selected_ids());
    target.set_hierarchy_anchor_id(source.get_hierarchy_anchor_id());
    target.set_hierarchy_drag_active(source.get_hierarchy_drag_active());
    target.set_hierarchy_drag_source_id(source.get_hierarchy_drag_source_id());
    target.set_hierarchy_drag_source_index(source.get_hierarchy_drag_source_index());
    target.set_hierarchy_drag_target_index(source.get_hierarchy_drag_target_index());
    target.set_hierarchy_drag_zone(source.get_hierarchy_drag_zone());
    // Panel-tab drag state. The drag handlers run on MAIN (floating tabs forward
    // their coordinates there), so mirror the active flag + dragged panel id back
    // to every floating bridge: a floating window's tab `moved`/release logic
    // compares `panel-drag-panel-id` against its own tab, and its tooltip gates on
    // `panel-drag-active`. The preview/avatar overlay itself lives only in
    // MainWindow, so the hovered-leaf/zone/rect fields are main-only.
    target.set_panel_drag_active(source.get_panel_drag_active());
    target.set_panel_drag_panel_id(source.get_panel_drag_panel_id());
    target.set_panel_drag_title(source.get_panel_drag_title());
    target.set_assets_list_view(source.get_assets_list_view());
    target.set_component_filter(source.get_component_filter());
    target.set_reference_filter(source.get_reference_filter());
    target.set_reference_kind(source.get_reference_kind());
    target.set_reference_asset_kind(source.get_reference_asset_kind());
    target.set_reference_collapsed_folders(source.get_reference_collapsed_folders());
    target.set_active_tool(source.get_active_tool());
    target.set_reparent_mark_status(source.get_reparent_mark_status());
    target.set_is_playing(source.get_is_playing());
    target.set_is_paused(source.get_is_paused());
    target.set_is_building(source.get_is_building());
    target.set_text_input_focused(source.get_text_input_focused());
    target.set_play_view_aspect(source.get_play_view_aspect());
    target.set_play_view_stats(source.get_play_view_stats());
    target.set_play_view_frame(source.get_play_view_frame());
    target.set_play_view_camera_status(source.get_play_view_camera_status());
}

/// Seed a freshly-created floating window's MenuBar models from the main window's
/// bridge. The scalar gating/label properties the MenuBar reads (undo-label,
/// can-undo, is-playing, has-selection, inspector-can-rename, text-input-focused,
/// …) are already mirrored by [`copy_bridge_view_state`] and the snapshot sinks;
/// this covers the two models the MenuBar iterates that those paths do not touch.
///
/// `window-menu` is shared by handle: the dock's `push_models` mutates the same
/// persistent `Rc<VecModel>` in place (never swapping the `ModelRc`), so handing
/// the floating bridge that same `ModelRc` keeps its Window menu live across every
/// later dock mutation with no re-push. `recent-project-rows` is replaced wholesale
/// on each launcher mutation, so this only seeds the current handle; the live feed
/// comes from [`refresh_recent_project_rows`], which re-mirrors to every floating
/// window on open / open-recent / clear.
fn bind_menu_models(source: &EditorBridge<'_>, target: &EditorBridge<'_>) {
    target.set_window_menu(source.get_window_menu());
    target.set_recent_project_rows(source.get_recent_project_rows());
}

fn sync_viewport_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_viewport_frame(frame.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_viewport_frame(frame.clone());
        }
    });
}

fn sync_play_view_frame_surfaces(window: &MainWindow, frame: slint::Image) {
    window
        .global::<EditorBridge>()
        .set_play_view_frame(frame.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_play_view_frame(frame.clone());
        }
    });
}

fn sync_play_state_surfaces(window: &MainWindow, playing: bool, paused: bool) {
    let bridge = window.global::<EditorBridge>();
    bridge.set_is_playing(playing);
    bridge.set_is_paused(paused);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            let bridge = floating.global::<EditorBridge>();
            bridge.set_is_playing(playing);
            bridge.set_is_paused(paused);
        }
    });
}

/// Set the shared `text-input-focused` flag on the main window and every floating
/// panel window. The native macOS menu bar is per-OS-window, so the Edit menu's
/// `!text-input-focused` gates must agree across every window: a field focused in
/// any window (or the root scope reclaiming focus) drives every menu bar through
/// this one fan-out, so the flag never goes stale on a non-emitting window.
fn set_text_input_focused_surfaces(window: &MainWindow, focused: bool) {
    window
        .global::<EditorBridge>()
        .set_text_input_focused(focused);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_text_input_focused(focused);
        }
    });
}

/// Clear the panel-tab drag state on the main window and every floating panel.
/// The drag globals live on the bridge so the avatar/preview overlay (in
/// MainWindow) and the per-window tab tooltips read one source of truth; resetting
/// every surface keeps a drag started in a floating window from leaving a stale
/// active flag behind. The hovered leaf/zone reset to -1 so a re-armed drag starts
/// with no spurious preview.
fn clear_panel_drag(window: &MainWindow) {
    let reset = |bridge: &EditorBridge<'_>| {
        bridge.set_panel_drag_active(false);
        bridge.set_panel_drag_panel_id(SharedString::new());
        bridge.set_panel_drag_title(SharedString::new());
        bridge.set_panel_drag_hovered_leaf(-1);
        bridge.set_panel_drag_hovered_zone(-1);
    };
    reset(&window.global::<EditorBridge>());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            reset(&floating.global::<EditorBridge>());
        }
    });
}

/// Mirror the background-build flag onto the main window and every floating panel
/// so the Build Scripts entry points and the Play button gate consistently
/// wherever the File menu / toolbar is shown.
fn set_is_building_surfaces(window: &MainWindow, building: bool) {
    window.global::<EditorBridge>().set_is_building(building);
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating.global::<EditorBridge>().set_is_building(building);
        }
    });
}

fn sync_play_view_camera_status_surfaces(window: &MainWindow, status: String) {
    let status = SharedString::from(status);
    window
        .global::<EditorBridge>()
        .set_play_view_camera_status(status.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_play_view_camera_status(status.clone());
        }
    });
}

fn viewport_size_from_surfaces(window: &MainWindow) -> (f32, f32) {
    surface_size_from_surfaces(window, dock::registry::VIEWPORT)
}

fn play_view_size_from_surfaces(window: &MainWindow) -> (f32, f32) {
    surface_size_from_surfaces(window, dock::registry::PLAY_VIEW)
}

fn surface_size_from_surfaces(window: &MainWindow, panel_id: &str) -> (f32, f32) {
    let bridge = window.global::<EditorBridge>();
    let main = if panel_id == dock::registry::PLAY_VIEW {
        (
            bridge.get_play_view_px_width(),
            bridge.get_play_view_px_height(),
        )
    } else if panel_id == dock::registry::VIEWPORT {
        (
            bridge.get_viewport_px_width(),
            bridge.get_viewport_px_height(),
        )
    } else {
        (0.0, 0.0)
    };
    if main.0 >= 1.0 && main.1 >= 1.0 {
        return main;
    }
    FLOATING_WINDOWS.with(|cell| {
        cell.borrow()
            .iter()
            .find_map(|floating| {
                let panel = floating.get_panel_id();
                if panel != panel_id {
                    return None;
                }
                let bridge = floating.global::<EditorBridge>();
                let size = if panel_id == dock::registry::PLAY_VIEW {
                    (
                        bridge.get_play_view_px_width(),
                        bridge.get_play_view_px_height(),
                    )
                } else {
                    (
                        bridge.get_viewport_px_width(),
                        bridge.get_viewport_px_height(),
                    )
                };
                (size.0 >= 1.0 && size.1 >= 1.0).then_some(size)
            })
            .unwrap_or(main)
    })
}

fn sync_console(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, &[EditorRefreshHint::Console]);
}

/// Surface an editor error to the live console panel (and stderr) rather than
/// failing silently. Used by the play / reflect paths where a failure would
/// otherwise leave the viewport frozen with no feedback. The caller must hold no
/// borrow of `host` when calling this.
fn push_console_error(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    message: String,
    source: &str,
) {
    eprintln!("acacia-editor-shell: {message}");
    host.borrow_mut()
        .service_mut()
        .push_console_entry(ConsoleEntry::error(message, source));
    sync_console(window, host);
}

/// Push an informational line into the editor console (mirrors
/// [`push_console_error`] for the project-switch handlers, which report
/// "Opened … in a new editor window" / "Project is already open." as info).
fn push_console_info(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    message: String,
    source: &str,
) {
    push_console_entry_synced(window, host, ConsoleEntry::info(message, source));
}

/// Push a pre-built console entry and re-sync the console surface. Lets callers
/// route warnings/errors (e.g. a failed external open) through the same path as
/// `push_console_info` without hardcoding the log level.
fn push_console_entry_synced(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    entry: ConsoleEntry,
) {
    host.borrow_mut().service_mut().push_console_entry(entry);
    sync_console(window, host);
}

/// Resolve the currently selected asset into its project-relative path and the
/// absolute path on disk (`project_root` joined with it). Returns `None` when no
/// asset is selected, so the Open / Reveal handlers can no-op silently. The
/// relative path is kept for the console message; the absolute path is what the
/// OS integration (`opener`) is handed.
fn selected_asset_paths(
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Path,
) -> Option<(String, PathBuf)> {
    let snapshot = host.borrow().service().snapshot();
    let relative = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| asset.path.clone())?;
    if relative.is_empty() {
        return None;
    }
    let absolute = project_root.join(&relative);
    Some((relative, absolute))
}

/// Refresh the File menu's Recent Projects rows from the launcher's persisted
/// list (most-recent first). Pushed into the main window's bridge and every
/// floating panel's bridge so a re-tabbed/floated File menu reads the same list.
fn refresh_recent_project_rows(window: &MainWindow, launcher: &LauncherService) {
    let rows = recent_project_rows(launcher);
    window
        .global::<EditorBridge>()
        .set_recent_project_rows(rows.clone());
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            floating
                .global::<EditorBridge>()
                .set_recent_project_rows(rows.clone());
        }
    });
}

/// Build the Slint `RecentProjectRow` model from the launcher's recent entries.
fn recent_project_rows(launcher: &LauncherService) -> ModelRc<RecentProjectRow> {
    let rows = launcher
        .recent_projects()
        .into_iter()
        .map(|entry| RecentProjectRow {
            name: SharedString::from(entry.name),
            path: SharedString::from(entry.path),
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}

/// Whether `candidate` resolves to the same project directory as the currently
/// open one. Canonicalizes both so a recents entry (already canonical) matches a
/// loaded root reported as a symlinked/relative path; falls back to a plain path
/// comparison when canonicalization fails (e.g. the path no longer exists), so a
/// missing project is simply treated as "not the current one" and the caller's
/// validation step reports it.
fn project_path_matches_current(candidate: &Path, current: &Path) -> bool {
    let resolved_candidate = candidate.canonicalize();
    let resolved_current = current.canonicalize();
    match (resolved_candidate, resolved_current) {
        (Ok(a), Ok(b)) => a == b,
        _ => candidate == current,
    }
}

/// Launch a second editor process pointed at `project_root` via the
/// `ACACIA_EDITOR_PROJECT` env var, leaving the current window open (VS Code-style
/// open-in-new-window). The shell is structurally single-project — the project
/// root is frozen into the action closures, viewport cache dirs, and dock layout
/// at startup — so switching projects spawns a fresh process rather than
/// reloading this one. On a macOS app-bundle run `current_exe` resolves inside
/// the `.app`; spawning that bare binary is fine (it is what dev runs do).
fn spawn_editor_for_project(project_root: &Path) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .env("ACACIA_EDITOR_PROJECT", project_root)
        .spawn()
        .map(|_child| ())
}

/// Default the New Project dialog's location field to the folder containing the
/// current project, so a freshly created project lands as a sibling of the open
/// one. Falls back to the project root itself when it has no parent (e.g. a
/// drive root), so the field is never empty (the editor always opens against a
/// real project directory).
fn default_new_project_location(project_root: &Path) -> PathBuf {
    project_root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| project_root.to_path_buf())
}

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

/// Wire the dock callbacks: tab selection, splitter drag, and the dock-area
/// resize round-trip. Each mutates the dock state, then re-solves and pushes
/// fresh leaf/splitter models. Mirrors `run_command`'s borrow-then-sync shape
/// over the dock cell, which is kept separate from the host cell so the two
/// borrows never nest.
fn wire_dock(window: &MainWindow, dock: &Rc<RefCell<DockState>>, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_dock_area_resized({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |w, h| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| state.set_area(w, h));
        }
    });

    // Record the dock area's window-relative origin so panel-tab drags (which
    // arrive in window coordinates) can be translated into dock-area space. No
    // re-solve: the origin only shifts the drag coordinate frame.
    bridge.on_dock_area_origin({
        let dock = Rc::clone(dock);
        move |x, y| {
            dock.borrow_mut().set_area_origin(x, y);
        }
    });

    bridge.on_select_tab({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |leaf, tab| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.select_tab(leaf.max(0) as usize, tab.max(0) as usize)
            });
        }
    });

    bridge.on_drag_splitter({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |index, cursor| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| {
                state.drag_splitter(index.max(0) as usize, cursor)
            });
        }
    });

    bridge.on_toggle_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let was_floating = dock.borrow().is_floating(&panel);
            with_dock_save(&dock, &window, |state| state.toggle_panel(&panel));
            if was_floating {
                remove_floating_panel(&panel);
            }
        }
    });

    bridge.on_reset_layout({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| state.reset());
        }
    });

    bridge.on_drop_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |leaf, panel, nx, ny| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.drop_panel(leaf.max(0) as usize, &panel, nx, ny)
            });
        }
    });

    // --- Panel-tab drag docking ---
    // A tab drag crossed the start threshold: seed the drag globals so the avatar
    // and preview render. No tree mutation yet — the drop decides where it lands.
    bridge.on_panel_drag_started({
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let drag = window.global::<EditorBridge>();
            drag.set_panel_drag_active(true);
            drag.set_panel_drag_panel_id(panel.clone());
            drag.set_panel_drag_title(SharedString::from(dock::registry::title_for(
                panel.as_str(),
            )));
            drag.set_panel_drag_hovered_leaf(-1);
            drag.set_panel_drag_hovered_zone(-1);
        }
    });

    // The dragged tab moved (window coords): hit-test the leaf under the cursor,
    // classify the drop zone within its body, and write the avatar position, the
    // hovered leaf/zone, and that leaf's window-relative rect back to the bridge so
    // the overlay can draw the preview. Non-mutating.
    bridge.on_panel_drag_moved({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_panel_drag_x(x);
            bridge.set_panel_drag_y(y);
            let state = dock.borrow();
            let (ax, ay) = state.window_to_area(x, y);
            match state.leaf_at(ax, ay) {
                Some(leaf) => {
                    let zone = state
                        .hover_zone(leaf, ax, ay)
                        .map(dock::bind::zone_to_int)
                        .unwrap_or(-1);
                    bridge.set_panel_drag_hovered_leaf(leaf as i32);
                    bridge.set_panel_drag_hovered_zone(zone);
                    if let Some((rx, ry, rw, rh)) = state.leaf_rect(leaf) {
                        // Back to window coords for the overlay (which lives at the
                        // window root, not inside the dock area).
                        let (ox, oy) = state.area_origin();
                        bridge.set_panel_drag_leaf_x(rx + ox);
                        bridge.set_panel_drag_leaf_y(ry + oy);
                        bridge.set_panel_drag_leaf_w(rw);
                        bridge.set_panel_drag_leaf_h(rh);
                    }
                }
                None => {
                    bridge.set_panel_drag_hovered_leaf(-1);
                    bridge.set_panel_drag_hovered_zone(-1);
                }
            }
        }
    });

    // The dragged tab was released (window coords). Over a leaf: dock the panel at
    // the resolved zone (center = add tab, edge = split). Outside every leaf: float
    // it into a native window (the same path the old dock-out button used). Either
    // way: clear the drag state, push fresh models, and persist the layout.
    bridge.on_panel_drag_dropped({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window
                .global::<EditorBridge>()
                .get_panel_drag_panel_id()
                .to_string();
            // Resolve the target from the cursor (dock-area coords).
            let target = {
                let state = dock.borrow();
                let (ax, ay) = state.window_to_area(x, y);
                state
                    .leaf_at(ax, ay)
                    .and_then(|leaf| state.hover_zone(leaf, ax, ay).map(|zone| (leaf, zone)))
            };
            clear_panel_drag(&window);
            if panel.is_empty() {
                return;
            }
            match target {
                Some((leaf, zone)) => {
                    with_dock_save(&dock, &window, |state| {
                        state.drop_panel_zone(leaf, panel.as_str(), zone)
                    });
                }
                None => {
                    let did_float = with_dock_save_result(&dock, &window, |state| {
                        state.float_panel(panel.as_str())
                    });
                    if did_float {
                        show_floating_panel(&window, &dock, &host, panel.as_str());
                    }
                }
            }
        }
    });

    bridge.on_dock_floating_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let docked = with_dock_save_result(&dock, &window, |state| {
                state.dock_floating_panel(panel.as_str())
            });
            if docked {
                remove_floating_panel(panel.as_str());
            }
        }
    });

    // Persist the layout at the end of a splitter drag (the live `moved` events
    // update weights without thrashing the disk).
    bridge.on_save_layout({
        let dock = Rc::clone(dock);
        move || {
            dock.borrow().save();
        }
    });
}

/// Mutate the dock state, then re-solve and push fresh models — all in one
/// borrow of the dock cell. The window borrow is independent.
fn with_dock(dock: &Rc<RefCell<DockState>>, window: &MainWindow, f: impl FnOnce(&mut DockState)) {
    let mut state = dock.borrow_mut();
    f(&mut state);
    state.push_models(window);
}

/// Like [`with_dock`], but also persists the layout — used for structural
/// changes (tab select, open/close, reset) that alter the saved spec. Resize and
/// live splitter drags use [`with_dock`] and persist separately.
fn with_dock_save(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState),
) {
    with_dock_save_result(dock, window, |state| {
        f(state);
    });
}

fn with_dock_save_result<T>(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState) -> T,
) -> T {
    let mut state = dock.borrow_mut();
    let result = f(&mut state);
    state.push_models(window);
    state.save();
    result
}

fn show_floating_panel(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
) {
    if floating_panel_exists(panel) {
        return;
    }
    let floating = match FloatingPanelWindow::new() {
        Ok(window) => window,
        Err(err) => {
            push_console_error(
                window,
                host,
                format!("failed to create floating panel {panel}: {err}"),
                "dock",
            );
            with_dock_save(dock, window, |state| {
                state.dock_floating_panel(panel);
            });
            return;
        }
    };
    floating.set_panel_id(SharedString::from(panel));
    floating.set_panel_title(SharedString::from(dock::registry::title_for(panel)));
    floating.window().set_size(LogicalSize::new(520.0, 620.0));
    let main_pos = window.window().position();
    let scale = window.window().scale_factor();
    let logical = LogicalPosition::from_physical(main_pos, scale);
    floating
        .window()
        .set_position(LogicalPosition::new(logical.x + 72.0, logical.y + 72.0));

    wire_floating_action_forwarders(&floating, window);
    // focus-window-root is per-window-local (NOT forwarded): a floating window's
    // popup search field must re-arm THIS floating window's root scope, not the
    // main window's, so a popup closed by any path restores focus here.
    floating.global::<EditorBridge>().on_focus_window_root({
        let weak = floating.as_weak();
        move || {
            if let Some(floating) = weak.upgrade() {
                floating.invoke_give_root_focus();
            }
        }
    });
    {
        let source = window.global::<EditorBridge>();
        let target = floating.global::<EditorBridge>();
        copy_bridge_view_state(&source, &target);
        bind_menu_models(&source, &target);
    }
    let snapshot = host.borrow().service().snapshot();
    sync_all_surfaces_to_floating(window, &floating, &snapshot);

    floating.window().on_close_requested({
        let weak = window.as_weak();
        let panel = panel.to_string();
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<EditorBridge>()
                    .invoke_dock_floating_panel(SharedString::from(panel.as_str()));
            }
            CloseRequestResponse::HideWindow
        }
    });

    if let Err(err) = floating.show() {
        push_console_error(
            window,
            host,
            format!("failed to show floating panel {panel}: {err}"),
            "dock",
        );
        with_dock_save(dock, window, |state| {
            state.dock_floating_panel(panel);
        });
        return;
    }
    // `show()` alone does not guarantee front ordering: when the float is
    // created inside a drag-release handler, AppKit finishes processing the
    // release in the (key) main window, which re-raises it over the brand-new
    // float — live symptom: a tab dragged outside the dock "floated" invisibly
    // behind the maximized main window.
    order_window_front(floating.window());
    FLOATING_WINDOWS.with(|cell| cell.borrow_mut().push(floating));
}

/// Order a just-shown window above its siblings and make it key. See the call
/// site in [`show_floating_panel`] for why `show()` alone is not enough.
#[cfg(target_os = "macos")]
fn order_window_front(window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let provider = window.window_handle();
    let Ok(handle) = provider.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: as in `set_main_window_document_edited` — the pointer is a live
    // NSView owned by the Slint winit backend for the duration of this call
    // (we are on the UI thread, mid event-loop).
    let ns_view: &objc2_app_kit::NSView =
        unsafe { appkit.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    if let Some(ns_window) = ns_view.window() {
        ns_window.makeKeyAndOrderFront(None);
    }
}

#[cfg(not(target_os = "macos"))]
fn order_window_front(_window: &slint::Window) {}

fn sync_all_surfaces_to_floating(
    window: &MainWindow,
    floating: &FloatingPanelWindow,
    snapshot: &EditorPanelSnapshot,
) {
    THUMBS.with(|thumbs| {
        let source = window.global::<EditorBridge>();
        let target = floating.global::<EditorBridge>();
        copy_bridge_view_state(&source, &target);
        dock::sinks::sync_all(floating, snapshot, thumbs);
        target.set_viewport_frame(source.get_viewport_frame());
        target.set_play_view_frame(source.get_play_view_frame());
    });
}

fn floating_panel_exists(panel: &str) -> bool {
    FLOATING_WINDOWS.with(|cell| {
        cell.borrow()
            .iter()
            .any(|floating| floating.get_panel_id().as_str() == panel)
    })
}

fn remove_floating_panel(panel: &str) {
    FLOATING_WINDOWS.with(|cell| {
        let mut windows = cell.borrow_mut();
        let mut removed = Vec::new();
        let mut index = 0;
        while index < windows.len() {
            if windows[index].get_panel_id().as_str() == panel {
                let _ = windows[index].hide();
                removed.push(windows.remove(index));
            } else {
                index += 1;
            }
        }
        // The dock-back button (and the floating menu bar's panel toggle) reach
        // here from INSIDE the floating window's own input dispatch. Dropping
        // the component instance there leaves Slint's process_mouse_input with
        // a dead weak — WindowInner::component() unwraps None and the panic
        // aborts across the AppKit frame. Hide now, drop one event-loop pass
        // later, after the dispatch that delivered the click has unwound.
        if !removed.is_empty() {
            slint::Timer::single_shot(Duration::ZERO, move || drop(removed));
        }
    });
}

fn wire_floating_action_forwarders(floating: &FloatingPanelWindow, window: &MainWindow) {
    let bridge = floating.global::<EditorBridge>();

    macro_rules! forward0 {
        ($on:ident, $invoke:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke();
                }
            });
        }};
    }
    macro_rules! forward1 {
        ($on:ident, $invoke:ident, $a:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a);
                }
            });
        }};
    }
    macro_rules! forward2 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b);
                }
            });
        }};
    }
    macro_rules! forward3 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b, $c);
                }
            });
        }};
    }
    macro_rules! forward4 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c, $d| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b, $c, $d);
                }
            });
        }};
    }
    macro_rules! forward5 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident, $e:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c, $d, $e| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b, $c, $d, $e);
                }
            });
        }};
    }
    macro_rules! forward7 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident, $e:ident, $f:ident, $g:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c, $d, $e, $f, $g| {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<EditorBridge>()
                        .$invoke($a, $b, $c, $d, $e, $f, $g);
                }
            });
        }};
    }

    forward7!(
        on_viewport_pointer,
        invoke_viewport_pointer,
        button,
        kind,
        alt,
        shift,
        control,
        x,
        y
    );
    forward2!(on_viewport_moved, invoke_viewport_moved, x, y);
    forward1!(on_viewport_scroll, invoke_viewport_scroll, delta);
    forward2!(on_viewport_key, invoke_viewport_key, key, pressed);
    forward0!(on_viewport_frame_selected, invoke_viewport_frame_selected);
    forward1!(on_select_node, invoke_select_node, id);
    forward3!(
        on_select_node_at,
        invoke_select_node_at,
        id,
        additive,
        range
    );
    forward1!(on_toggle_expand, invoke_toggle_expand, id);
    forward2!(on_set_node_active, invoke_set_node_active, id, active);
    forward3!(on_drop_node, invoke_drop_node, id, target, zone);
    forward2!(
        on_drop_asset_onto_node,
        invoke_drop_asset_onto_node,
        asset,
        node
    );
    forward1!(
        on_hierarchy_filter_changed,
        invoke_hierarchy_filter_changed,
        value
    );
    forward0!(on_create_node, invoke_create_node);
    forward1!(on_create_node_preset, invoke_create_node_preset, key);
    forward0!(on_duplicate_node, invoke_duplicate_node);
    forward0!(on_save_node_asset, invoke_save_node_asset);
    forward0!(on_delete_node, invoke_delete_node);
    forward1!(on_rename_node, invoke_rename_node, name);
    forward2!(
        on_edit_transform_field,
        invoke_edit_transform_field,
        field,
        value
    );
    forward3!(
        on_edit_component_field,
        invoke_edit_component_field,
        component,
        field,
        value
    );
    forward5!(
        on_edit_array,
        invoke_edit_array,
        node_id,
        component,
        field_key,
        op,
        index
    );
    forward3!(
        on_edit_script_field,
        invoke_edit_script_field,
        script,
        field,
        value
    );
    forward2!(on_edit_asset_field, invoke_edit_asset_field, field, value);
    forward2!(
        on_edit_project_setting,
        invoke_edit_project_setting,
        field,
        value
    );
    forward1!(on_set_inspector_locked, invoke_set_inspector_locked, locked);
    forward1!(on_set_inspector_debug, invoke_set_inspector_debug, debug);
    forward1!(
        on_component_filter_changed,
        invoke_component_filter_changed,
        value
    );
    forward2!(
        on_reference_picker_opened,
        invoke_reference_picker_opened,
        kind,
        asset_kind
    );
    forward1!(
        on_reference_filter_changed,
        invoke_reference_filter_changed,
        value
    );
    forward1!(
        on_reference_toggle_folder,
        invoke_reference_toggle_folder,
        path
    );
    forward2!(on_attach_component, invoke_attach_component, kind, value);
    forward1!(on_remove_component, invoke_remove_component, component);
    forward1!(on_reset_component, invoke_reset_component, component);
    forward1!(on_detach_script, invoke_detach_script, script);
    forward2!(
        on_set_script_enabled,
        invoke_set_script_enabled,
        script,
        enabled
    );
    forward1!(on_toggle_section_fold, invoke_toggle_section_fold, key);
    forward1!(
        on_set_all_sections_folded,
        invoke_set_all_sections_folded,
        collapsed
    );
    forward2!(on_revert_field, invoke_revert_field, component, field);
    forward0!(on_revert_all, invoke_revert_all);
    forward0!(on_mark_reparent_source, invoke_mark_reparent_source);
    forward0!(on_move_into_selected, invoke_move_into_selected);
    forward0!(on_undo, invoke_undo);
    forward0!(on_redo, invoke_redo);
    // Edit > Project Settings…: switch the inspector to the project-settings
    // target. The only MenuBar callback the panel-content forwarders did not
    // already cover (no panel emits it), so a floated menu's entry was inert.
    forward0!(on_select_project_settings, invoke_select_project_settings);
    forward0!(on_save_world, invoke_save_world);
    forward0!(on_file_new_world, invoke_file_new_world);
    forward0!(on_file_open_world, invoke_file_open_world);
    forward0!(on_file_save_world_as, invoke_file_save_world_as);
    forward0!(on_file_close_world, invoke_file_close_world);
    forward0!(on_file_open_project, invoke_file_open_project);
    forward0!(on_file_new_project, invoke_file_new_project);
    forward1!(
        on_file_open_recent_project,
        invoke_file_open_recent_project,
        path
    );
    forward0!(
        on_file_clear_recent_projects,
        invoke_file_clear_recent_projects
    );
    forward0!(on_clear_selection, invoke_clear_selection);
    forward0!(on_restore_root_focus, invoke_restore_root_focus);
    // A field focused in a floating window must gate every window's menu bar too,
    // so forward to the main bridge's fan-out (it re-broadcasts to all surfaces,
    // including this floating one).
    forward1!(on_set_text_focus, invoke_set_text_focus, focused);
    forward0!(on_enter_play, invoke_enter_play);
    forward0!(on_exit_play, invoke_exit_play);
    forward0!(on_pause_play, invoke_pause_play);
    forward0!(on_step_frame, invoke_step_frame);
    forward0!(on_build_scripts, invoke_build_scripts);
    forward1!(on_cancel_job, invoke_cancel_job, id);
    forward0!(on_clear_finished_jobs, invoke_clear_finished_jobs);
    forward1!(on_set_tool, invoke_set_tool, tool);
    forward1!(on_select_asset, invoke_select_asset, id);
    forward1!(on_select_folder, invoke_select_folder, folder);
    forward1!(on_asset_filter_changed, invoke_asset_filter_changed, value);
    forward0!(on_import_asset, invoke_import_asset);
    forward0!(on_reimport_asset, invoke_reimport_asset);
    forward0!(on_reimport_stale_assets, invoke_reimport_stale_assets);
    forward0!(on_refresh_assets, invoke_refresh_assets);
    forward0!(on_create_folder, invoke_create_folder);
    forward0!(on_create_material, invoke_create_material);
    forward1!(on_create_data_asset, invoke_create_data_asset, type_name);
    forward0!(on_create_animation_clip, invoke_create_animation_clip);
    forward0!(on_create_ui_document, invoke_create_ui_document);
    forward0!(on_create_script, invoke_create_script);
    forward1!(
        on_create_primitive_mesh,
        invoke_create_primitive_mesh,
        shape
    );
    forward1!(on_rename_asset, invoke_rename_asset, name);
    forward1!(on_set_asset_labels, invoke_set_asset_labels, labels);
    forward0!(on_move_asset, invoke_move_asset);
    forward0!(on_delete_asset, invoke_delete_asset);
    forward0!(on_open_asset, invoke_open_asset);
    forward0!(on_reveal_asset, invoke_reveal_asset);
    forward0!(on_instantiate_node_asset, invoke_instantiate_node_asset);
    forward0!(on_clear_console, invoke_clear_console);
    forward1!(on_submit_command, invoke_submit_command, text);
    forward1!(on_select_frame, invoke_select_frame, frame);
    forward1!(on_toggle_profiling, invoke_toggle_profiling, enabled);
    forward1!(on_toggle_follow_live, invoke_toggle_follow_live, enabled);
    forward0!(on_export_trace, invoke_export_trace);
    // Panel-tab drag: a tab dragged in a FLOATING window streams its window-
    // relative coordinates to MAIN, which owns the single DockState and the drag
    // overlay. Without these forwarders, dragging a tab in a floating window would
    // be inert (the floating bridge's callbacks unconnected).
    forward1!(on_panel_drag_started, invoke_panel_drag_started, panel);
    forward2!(on_panel_drag_moved, invoke_panel_drag_moved, x, y);
    forward2!(on_panel_drag_dropped, invoke_panel_drag_dropped, x, y);
    forward1!(on_dock_floating_panel, invoke_dock_floating_panel, panel);
    forward2!(on_select_tab, invoke_select_tab, leaf, tab);
    forward2!(on_drag_splitter, invoke_drag_splitter, index, cursor);
    forward2!(on_dock_area_resized, invoke_dock_area_resized, w, h);
    forward2!(on_dock_area_origin, invoke_dock_area_origin, x, y);
    forward1!(on_toggle_panel, invoke_toggle_panel, panel);
    forward4!(on_drop_panel, invoke_drop_panel, leaf, panel, nx, ny);
    forward0!(on_reset_layout, invoke_reset_layout);
    forward0!(on_save_layout, invoke_save_layout);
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
fn run_command(
    host: &Rc<RefCell<EditorHost>>,
    window: &MainWindow,
    f: impl FnOnce(&mut EditorService) -> EditorCommandResult,
) -> EditorCommandResult {
    let result = {
        let mut host = host.borrow_mut();
        f(host.service_mut())
    };
    // Borrow released above; `apply_refresh` re-borrows to snapshot + repaint.
    apply_refresh(window, host, &result.refresh_hints);
    result
}

/// After a "Create" command lands a new asset, scope the browser to its fixed
/// `folder` (prefix-less stored form) and select it by `asset_id`, folding the
/// follow-up commands' refresh hints into `base` so the single `run_command`
/// sync repaints everything at once. The new asset becomes visible and selected
/// so the selection-strip rename field is ready for inline rename. A no-op when
/// the create failed or no id resolved.
fn reveal_created_asset(
    service: &mut EditorService,
    mut base: EditorCommandResult,
    folder: &str,
    asset_id: &str,
) -> EditorCommandResult {
    if base.status == EditorCommandStatus::Failed {
        return base;
    }
    merge_command_hints(&mut base, service.set_asset_browser_folder(folder));
    if !asset_id.is_empty() {
        merge_command_hints(&mut base, service.select_asset(asset_id));
    }
    base
}

/// Append `source`'s refresh hints onto `target`, skipping duplicates. Lets a
/// wire chain several service calls under one `run_command` and still sync each
/// touched surface exactly once.
fn merge_command_hints(target: &mut EditorCommandResult, source: EditorCommandResult) {
    for hint in source.refresh_hints {
        if !target.refresh_hints.contains(&hint) {
            target.refresh_hints.push(hint);
        }
    }
}

/// Resolve the registered asset id for a project-relative `path` in the freshly
/// refreshed snapshot. Used by the clip / UI-document / script create wires,
/// whose service methods return the new path rather than the id.
fn asset_id_for_path(service: &EditorService, path: &str) -> String {
    service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .map(|asset| asset.id)
        .unwrap_or_default()
}

/// Split a comma-separated labels string into individual labels: trim each entry
/// and drop the empties so trailing commas or stray whitespace never produce a
/// blank label. The service normalizes (dedupes/sorts) on its side.
fn parse_labels(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string)
        .collect()
}

/// Repaint the panels named by `hints` and reflect a scene-affecting edit into the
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
            {
                let frames = if hints.contains(&EditorRefreshHint::World) {
                    VIEWPORT_SETTLE_FRAME_REQUESTS
                } else {
                    VIEWPORT_SINGLE_FRAME_REQUEST
                };
                request_viewport_frames(&handles.viewport_frame_requests, frames);
                if hints.contains(&EditorRefreshHint::World) {
                    request_viewport_frames(
                        &handles.play_view_frame_requests,
                        VIEWPORT_SETTLE_FRAME_REQUESTS,
                    );
                }
            }
        }
    });
    if hints.contains(&EditorRefreshHint::World) {
        reflect_scene_to_viewport(window, host);
    }
}

/// Run one live-control request line on the UI thread: dispatch it against the
/// live host, then repaint exactly as a UI action would, and return the encoded
/// response line. Wrapped in `catch_unwind` so a dispatch panic still yields a
/// reply -- the transport reader must never deadlock waiting for one.
fn control_dispatch_on_ui(window: &MainWindow, line: &str) -> String {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        LIVE.with(|cell| {
            let guard = cell.borrow();
            let Some(handles) = guard.as_ref() else {
                return protocol::session_error_json("live control handles are not installed");
            };
            // Live-only routes act on the renderer / play state the window owns;
            // everything else is a generic editor host dispatch that repaints via
            // `apply_refresh` so a human watching sees the agent's edit land live.
            match parse_live_route(line) {
                Some(LiveRoute::RenderFrame { width, height }) => {
                    live_render_frame(handles, width, height)
                }
                Some(LiveRoute::Play(action)) => live_play(window, handles, action),
                None => {
                    let outcome = {
                        let mut host = handles.host.borrow_mut();
                        protocol::dispatch_session_line(&mut host, line)
                    };
                    apply_refresh(window, &handles.host, &outcome.hints);
                    outcome.json
                }
            }
        })
    }))
    .unwrap_or_else(|_| protocol::session_error_json("live editor request panicked"))
}

/// A live-only request that acts on the running window's renderer / play state
/// rather than a generic editor host route.
enum LiveRoute {
    /// Capture the live viewport as a PNG (optionally at a requested size).
    RenderFrame {
        width: Option<u32>,
        height: Option<u32>,
    },
    /// Drive the visible play path.
    Play(PlayAction),
}

enum PlayAction {
    Enter,
    Exit,
    State,
}

/// Recognize the live-only routes by `api`, pulling their arguments out of the
/// already-framed request line. Returns `None` for every generic host route, which
/// the caller then dispatches normally.
fn parse_live_route(line: &str) -> Option<LiveRoute> {
    let value = serde_json::from_str::<serde_json::Value>(line).ok()?;
    let api = value.get("api")?.as_str()?;
    let args = value.get("arguments");
    let arg_u32 = |key: &str| {
        args.and_then(|a| a.get(key))
            .and_then(serde_json::Value::as_u64)
            .map(|v| v as u32)
    };
    match api {
        "Acacia.Editor.Live.RenderFrame" => Some(LiveRoute::RenderFrame {
            width: arg_u32("width"),
            height: arg_u32("height"),
        }),
        "Acacia.Editor.Live.Play" => {
            let action = args
                .and_then(|a| a.get("action"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("state");
            let action = match action {
                "enter" => PlayAction::Enter,
                "exit" => PlayAction::Exit,
                _ => PlayAction::State,
            };
            Some(LiveRoute::Play(action))
        }
        _ => None,
    }
}

/// Render the live viewport and return it as a base64 PNG -- exactly the pixels on
/// screen. An explicit width/height resizes the offscreen target for this capture;
/// the next render-timer tick restores the on-screen panel size.
fn live_render_frame(handles: &LiveHandles, width: Option<u32>, height: Option<u32>) -> String {
    let (bytes, w, h) = {
        let mut renderer = handles.renderer.borrow_mut();
        if let (Some(w), Some(h)) = (width, height) {
            renderer.resize(w.clamp(1, 4096), h.clamp(1, 4096));
        }
        let mut bytes = renderer.render();
        if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
            bytes = frame;
        }
        (bytes, renderer.width(), renderer.height())
    };
    match encode_png(&bytes, w, h) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_json(serde_json::json!({
                "width": w,
                "height": h,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => live_error_json(&format!("render_frame encode failed: {err}")),
    }
}

/// Drive the VISIBLE play path over the wire. `enter`/`exit` reuse the same
/// `enter_play`/`exit_play` the Play/Stop button uses, so the 16ms timer steps and
/// overlays the live world in the viewport just as it does for a human; `state`
/// reports the play flag and whether the runtime session is live.
fn live_play(window: &MainWindow, handles: &LiveHandles, action: PlayAction) -> String {
    let result = match action {
        PlayAction::Enter => enter_play(
            window,
            &handles.host,
            &handles.play_backend,
            &handles.playing,
            &handles.paused,
            handles.project_root.as_path(),
        ),
        PlayAction::Exit => exit_play(
            window,
            &handles.host,
            &handles.play_backend,
            &handles.playing,
            &handles.paused,
            &handles.renderer,
            &handles.play_renderer,
            &handles.play_view_frame_requests,
        ),
        PlayAction::State => Ok(()),
    };
    match result {
        Ok(()) => {
            let playing = *handles.playing.borrow();
            let active = handles.play_backend.borrow().is_active();
            live_success_json(serde_json::json!({ "playing": playing, "active": active }))
        }
        Err(err) => live_error_json(&err),
    }
}

/// Advance the running play backend by exactly one fixed simulation frame and
/// fold the resulting live transforms onto the authoring scene, returning the
/// overlaid scene to present (`None` when nothing stepped) and any error.
///
/// This is the single-tick body the render timer runs each tick while play mode
/// is running (and not paused), and the Step button runs once while paused -- so
/// stepping is identical whether driven by the clock or by hand. The play backend
/// has no pause concept (see `RuntimePlayBackend::step`): not calling this IS
/// pausing. If the runtime session died mid-step, play mode is dropped here
/// (playing + paused reset, surfaces synced) so callers fall back to edit mode.
fn step_play_world(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    play_render_surface: Option<ViewportSurfaceMetrics>,
) -> (Option<NodeFile>, Option<String>) {
    let mut error: Option<String> = None;
    let mut live_scene: Option<NodeFile> = None;
    {
        let mut backend = play_backend.borrow_mut();
        if backend.is_active() {
            if let Some((w, h)) = play_render_surface.map(ViewportSurfaceMetrics::size) {
                if let Err(err) = backend.set_viewport_size(w, h) {
                    error = Some(format!("play viewport resize failed: {err}"));
                }
            }
            let stepped = backend.step(1).and_then(|_| backend.snapshot());
            match stepped {
                Ok(live) => match host.borrow().service().to_node_file() {
                    Ok(mut base) => {
                        overlay_live_transforms(&mut base, &live);
                        live_scene = Some(base);
                    }
                    Err(err) => {
                        error = Some(format!("play base serialize failed: {err}"));
                    }
                },
                Err(err) => {
                    error = Some(format!("play stopped: {err}"));
                }
            }
        }
        if !backend.is_active() {
            drop(backend);
            *playing.borrow_mut() = false;
            *paused.borrow_mut() = false;
            sync_play_state_surfaces(window, false, false);
        }
    }
    (live_scene, error)
}

/// Enter play mode: serialize the current authoring scene and load it into the
/// runtime backend, flipping the shared play flag and the toolbar button. Shared
/// by the Play button and the live `play.enter` route.
fn enter_play(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    project_root: &Path,
) -> Result<(), String> {
    let scene = host
        .borrow()
        .service()
        .to_node_file()
        .map_err(|err| format!("play serialize failed: {err}"))?;
    let scale = window.window().scale_factor();
    let (w_log, h_log) = play_view_size_from_surfaces(window);
    let width = ((w_log.max(1.0) * scale).round() as i64).clamp(1, 4096) as u32;
    let height = ((h_log.max(1.0) * scale).round() as i64).clamp(1, 4096) as u32;
    {
        let mut backend = play_backend.borrow_mut();
        backend
            .set_viewport_size(width, height)
            .and_then(|_| backend.enter(&scene, project_root))
            .map_err(|err| format!("enter play failed: {err}"))?;
    }
    *playing.borrow_mut() = true;
    // A fresh session always begins running, never paused.
    *paused.borrow_mut() = false;
    sync_play_state_surfaces(window, true, false);
    Ok(())
}

/// Exit play mode: tear the runtime session down, return to edit mode, and restore
/// the authoring scene in the viewport. Shared by the Stop button and the live
/// `play.exit` route.
fn exit_play(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    play_view_frame_requests: &Rc<RefCell<u8>>,
) -> Result<(), String> {
    let _ = play_backend.borrow_mut().exit();
    *playing.borrow_mut() = false;
    *paused.borrow_mut() = false;
    sync_play_state_surfaces(window, false, false);
    let scene = host
        .borrow()
        .service()
        .to_node_file()
        .map_err(|err| format!("exit-play world restore failed: {err}"))?;
    renderer
        .borrow_mut()
        .reload_world(&scene)
        .map_err(|err| format!("exit-play reload failed: {err}"))?;
    play_renderer
        .borrow_mut()
        .reload_runtime_world(&scene)
        .map_err(|err| format!("exit-play play view reload failed: {err}"))?;
    request_viewport_frames(play_view_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
    Ok(())
}

/// Encode a tightly packed RGBA8 buffer as PNG bytes in memory.
fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "pixel buffer size does not match the frame dimensions".to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

/// Wrap a live-route success value in the same `{value,error,message,refreshHints}`
/// envelope the host responses use, so every wire reply is uniform.
fn live_success_json(value: serde_json::Value) -> String {
    serde_json::to_string(&serde_json::json!({
        "value": value,
        "error": serde_json::Value::Null,
        "message": "",
        "refreshHints": [],
    }))
    .unwrap_or_else(|err| {
        protocol::session_error_json(&format!("failed to encode response: {err}"))
    })
}

/// A live-route error in the shared response envelope.
fn live_error_json(message: &str) -> String {
    serde_json::to_string(&serde_json::json!({
        "value": serde_json::Value::Null,
        "error": serde_json::json!({ "kind": "State", "message": message }),
        "message": "",
        "refreshHints": [],
    }))
    .unwrap_or_else(|_| protocol::session_error_json(message))
}

/// Re-serialize the editor's current authoring scene and reload it into the live
/// viewport renderer so a scene-affecting edit is visible immediately. No-op
/// while play mode owns the viewport, or before the renderer is registered (e.g.
/// smoke mode). The caller has already dropped its `host` borrow and the renderer
/// is a distinct cell, so this never double-borrows.
fn reflect_scene_to_viewport(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    // Clone the handles out so the REFLECT borrow is released before we touch the
    // renderer (avoids nesting the thread-local borrow under the renderer borrow).
    let Some((renderer, play_renderer, playing, viewport_frame_requests, play_view_frame_requests)) =
        REFLECT.with(|cell| {
            cell.borrow().as_ref().map(|handles| {
                (
                    Rc::clone(&handles.renderer),
                    Rc::clone(&handles.play_renderer),
                    Rc::clone(&handles.playing),
                    Rc::clone(&handles.viewport_frame_requests),
                    Rc::clone(&handles.play_view_frame_requests),
                )
            })
        })
    else {
        return;
    };
    if *playing.borrow() {
        return;
    }
    // Bind the result so the `host` borrow is released before `push_console_error`
    // (which borrows `host` mutably) can run in an error arm.
    let scene = host.borrow().service().to_node_file();
    let scene = match scene {
        Ok(scene) => scene,
        Err(err) => {
            push_console_error(
                window,
                host,
                format!("reflect serialize failed: {err}"),
                "editor",
            );
            return;
        }
    };
    let world_reload = renderer.borrow_mut().reload_world(&scene);
    let play_reload = play_renderer.borrow_mut().reload_runtime_world(&scene);
    if let Err(err) = world_reload {
        push_console_error(
            window,
            host,
            format!("reflect reload failed: {err}"),
            "editor",
        );
    } else if let Err(err) = play_reload {
        push_console_error(
            window,
            host,
            format!("reflect play view reload failed: {err}"),
            "editor",
        );
    } else {
        request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_viewport_frames(&play_view_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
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
/// Run the blocking script build on a detached thread and report the result back
/// over `tx`. The blocking call is wrapped in `catch_unwind` so a panicking build
/// (e.g. a `dotnet` integration that aborts) still produces a `Failure` completion
/// rather than leaving the job stuck `Running` forever. The send is best-effort:
/// if the receiver (the viewport timer) is gone the editor is shutting down.
fn spawn_build_scripts_thread(
    tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    job_id: EditorJobId,
    params: BuildScriptsParams,
    cancel: BuildCancelHandle,
) {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind({
            let cancel = cancel.clone();
            move || project::run_build_scripts_blocking(&params, &cancel)
        });
        let completion = match result {
            Ok(Ok(outcome)) => BuildScriptsCompletion::Success { job_id, outcome },
            // A cancelled build is distinct from a real failure: the worker
            // returns `BuildCancelled` when the handle was tripped. Map it to the
            // Cancelled completion so the drain leaves the (already-Cancelled) job
            // alone instead of failing it.
            Ok(Err(EditorProjectError::BuildCancelled)) => {
                BuildScriptsCompletion::Cancelled { job_id }
            }
            Ok(Err(error)) => BuildScriptsCompletion::Failure { job_id, error },
            Err(_) => BuildScriptsCompletion::Failure {
                job_id,
                error: EditorProjectError::DotnetBuildFailed(
                    "the script build thread panicked".to_string(),
                ),
            },
        };
        let _ = tx.send(completion);
    });
}

fn wire_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    launcher: &Rc<LauncherService>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    play_view_frame_requests: &Rc<RefCell<u8>>,
    build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
) {
    let reparent_source: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let bridge = window.global::<EditorBridge>();

    bridge.on_select_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            run_command(&host, &window, move |service| service.select_node(&id));
        }
    });

    bridge.on_create_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.create_scene_node());
        }
    });

    // Typed-node creation: resolve the preset key to its base name + component
    // set, then create the node pre-fitted with those components as one undoable
    // command. An unknown key is a no-op (the menu only ever sends keys from the
    // preset table, so this is just defense in depth).
    bridge.on_create_node_preset({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(preset) = node_presets::preset_for_key(&key) else {
                return;
            };
            run_command(&host, &window, |service| {
                let (result, _) = service.create_scene_node_with_preset(
                    preset.base_name,
                    preset.components,
                    preset.dimension,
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
                    .set_hierarchy_selected_ids(string_model(Vec::new()));
                let snapshot = host.borrow().service().snapshot();
                sync_hierarchy_surfaces(&window, &snapshot);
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
            let id = id.to_string();
            let active = host.borrow().service().snapshot().selected_node_id;
            let visible = bridge
                .get_hierarchy_rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>();
            // Additive (Ctrl) extends the *live* selection, never a stale leftover
            // set from an unrelated command; Shift extends from the fixed anchor.
            let base = effective_selection(&window, &active);
            let anchor = bridge.get_hierarchy_anchor_id().to_string();
            let next = compute_selection(&id, additive, range, &anchor, &base, &visible);
            // Plain / Ctrl clicks reset the range anchor; Shift clicks keep it.
            if !range {
                bridge.set_hierarchy_anchor_id(SharedString::from(id.as_str()));
            }
            // The active node must be a member of the resulting set so the highlight
            // gate stays live (otherwise a Ctrl-remove would orphan the set).
            let next_active = active_after_selection(&next, &id);
            bridge.set_hierarchy_selected_ids(string_model(next.clone()));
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
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_hierarchy_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_hierarchy_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchy_surfaces(&window, &snapshot);
        }
    });

    // Per-row active/visibility toggle.
    bridge.on_set_node_active({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |id, active| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let id = id.to_string();
            run_command(&host, &window, move |service| {
                service.set_node_active(&id, active)
            });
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
            bridge.set_hierarchy_drag_active(false);
            let source_id = source_id.to_string();
            let Some(target) = bridge
                .get_hierarchy_rows()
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
    bridge.on_hierarchy_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_hierarchy_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchy_surfaces(&window, &snapshot);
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
            run_command(&host, &window, move |service| {
                service.set_node_transform_field(&node_id, &field, &value)
            });
        }
    });

    // Inline component-field edits from the inspector's bool/enum/text widgets.
    // The widget reports the component key, the descriptor field name, and the
    // raw text; the service parses per the field type and rejects bad input to
    // the console without mutating.
    bridge.on_edit_component_field({
        let host = Rc::clone(host);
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
            run_command(&host, &window, move |service| {
                service.set_node_component_field(&node_id, &component, &field, &value)
            });
        }
    });

    // Structure edits (insert / remove / move) on an expanded component array
    // field. The dispatching row passes the inspector target node id directly, so
    // this edits the named node without touching the selection. `field_key` is
    // reduced to the bare array path; an unmappable op/index (e.g. move-up at the
    // top, an unknown op) silently no-ops here.
    bridge.on_edit_array({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |node_id, component, field_key, op, index| {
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
            let component = component.to_string();
            let path = array_path_from_field_key(&field_key).to_string();
            run_command(&host, &window, move |service| {
                service.mutate_node_component_array(&node_id, &component, &path, array_op)
            });
        }
    });

    // Inline script-field edits from the inspector's bool/text widgets. The
    // widget reports the script key, the serialized field name, and the raw
    // text; the service coerces it to the existing value's type and rejects bad
    // input to the console without mutating.
    bridge.on_edit_script_field({
        let host = Rc::clone(host);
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
            run_command(&host, &window, move |service| {
                service.set_node_script_field(&node_id, &script, &field, &value)
            });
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
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let field = field.to_string();
            let value = value.to_string();
            run_command(&host, &window, move |service| {
                service.set_project_setting(&field, &value)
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

    // Revert one overridden prefab-instance property to the prefab baseline. The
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

    // Revert every override on the selected node's prefab instance.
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

    bridge.on_undo({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.undo());
        }
    });

    bridge.on_redo({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.redo());
        }
    });

    bridge.on_save_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.save_world());
        }
    });

    // File > New World. Prompts to save unsaved edits, then replaces the active
    // world with a fresh in-memory one. `new_scene(None)` keeps the service's
    // default untitled path; its World refresh hint rebuilds the viewport through
    // `reflect_scene_to_viewport`, exactly like undo/redo do.
    bridge.on_file_new_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            run_command(&host, &window, |service| service.new_scene(None));
        }
    });

    // File > Open World. Prompts to save, then opens a project-rooted file picker.
    // The pick is rebased to a project-relative path; an outside-project pick is
    // rejected up front with a console error (worlds must live under the project).
    bridge.on_file_open_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            let root = Rc::clone(&project_root);
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .pick_file()
            else {
                return;
            };
            let rel = match world_open_argument(&root, &picked) {
                Ok(rel) => rel,
                Err(message) => {
                    push_console_error(&window, &host, message, "project");
                    return;
                }
            };
            run_command(&host, &window, move |service| service.open_scene(&rel));
        }
    });

    // File > Save World As. Opens a project-rooted save dialog seeded with the
    // current document's file name, rebases the chosen path, and repoints + saves
    // the document there. Outside-project picks fall through to an absolute path
    // so `save_world_as` reports the rejection via the console.
    bridge.on_file_save_world_as({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let root = Rc::clone(&project_root);
            let seed = save_world_as_filename_seed(host.borrow().service().world_document_path());
            let Some(picked) = rfd::FileDialog::new()
                .set_directory(root.as_path())
                .set_file_name(&seed)
                .save_file()
            else {
                return;
            };
            let arg = project_relative_path(&root, &picked)
                .unwrap_or_else(|| picked.to_string_lossy().into_owned());
            run_command(&host, &window, move |service| service.save_world_as(&arg));
        }
    });

    // File > Close World. Prompts to save, then drops the active world document.
    // The World refresh hint rebuilds the (now empty) viewport.
    bridge.on_file_close_world({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !confirm_discard_unsaved_world(&host, &window) {
                return;
            }
            run_command(&host, &window, |service| service.close_world_document());
        }
    });

    // File > Open Project. Picks a directory, validates+records it through the
    // launcher, then opens it in a NEW editor window (the shell is structurally
    // single-project, so this window stays open -- there is no save prompt, the
    // current document is untouched). A non-project pick is reported via a native
    // info dialog. Refreshes the Recent Projects rows on success.
    bridge.on_file_open_project({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let launcher = Rc::clone(launcher);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(picked) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            let result = match launcher.open_project(&picked) {
                Ok(result) => result,
                Err(err) => {
                    rfd::MessageDialog::new()
                        .set_level(rfd::MessageLevel::Info)
                        .set_title("Open Project")
                        .set_description(format!(
                            "Not an Acacia project: {}\n\n{err}",
                            picked.display()
                        ))
                        .set_buttons(rfd::MessageButtons::Ok)
                        .show();
                    return;
                }
            };
            let opened_dir = result
                .project
                .as_ref()
                .map(|entry| PathBuf::from(&entry.path))
                .unwrap_or(picked);
            let opened_name = result
                .project
                .as_ref()
                .map(|entry| entry.name.clone())
                .unwrap_or_else(|| opened_dir.display().to_string());
            if let Err(err) = spawn_editor_for_project(&opened_dir) {
                push_console_error(
                    &window,
                    &host,
                    format!("Failed to open a new editor window: {err}"),
                    "project",
                );
            } else {
                push_console_info(
                    &window,
                    &host,
                    format!("Opened {opened_name} in a new editor window."),
                    "project",
                );
            }
            refresh_recent_project_rows(&window, &launcher);
        }
    });

    // File > New Project... opens the in-editor modal overlay. Seeds the location
    // to the folder containing the current project (so a sibling project lands
    // next to it) and clears the name / error / template back to defaults, then
    // raises the dialog. The actual scaffolding happens on Confirm.
    bridge.on_file_new_project({
        let weak = window.as_weak();
        let project_root = Rc::clone(project_root);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_new_project_name(SharedString::from(""));
            bridge.set_new_project_location(SharedString::from(
                default_new_project_location(project_root.as_path())
                    .display()
                    .to_string(),
            ));
            bridge.set_new_project_template(0);
            bridge.set_new_project_error(SharedString::from(""));
            bridge.set_new_project_dialog_open(true);
        }
    });

    // Browse... in the New Project dialog. Opens the native folder picker for the
    // parent location and writes the pick back into the dialog field. The dialog
    // is a root overlay (not a PopupWindow), so the native picker stealing focus
    // does not close it. A cancelled pick leaves the field untouched.
    bridge.on_new_project_browse_location({
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let mut dialog = rfd::FileDialog::new();
            let current = bridge.get_new_project_location().to_string();
            let current_path = PathBuf::from(&current);
            if current_path.is_dir() {
                dialog = dialog.set_directory(&current_path);
            }
            if let Some(picked) = dialog.pick_folder() {
                bridge.set_new_project_location(SharedString::from(picked.display().to_string()));
            }
        }
    });

    // Cancel: dismiss the dialog without scaffolding.
    bridge.on_new_project_cancel({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<EditorBridge>()
                    .set_new_project_dialog_open(false);
            }
        }
    });

    // Create: validate the request, scaffold (synchronously on the UI thread --
    // a project is ~35 small file writes, fast enough not to warrant a worker
    // thread), record it in recents, then open it in a new editor process exactly
    // like Open Project. A validation or scaffold failure sets the inline error
    // text and leaves the dialog open so the user can correct it.
    bridge.on_new_project_confirm({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let launcher = Rc::clone(launcher);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let name = bridge.get_new_project_name().to_string();
            let location = bridge.get_new_project_location().to_string();
            let template =
                new_project::ProjectTemplateChoice::from_key(bridge.get_new_project_template());

            let validated = match new_project::validate_new_project(&name, &location) {
                Ok(validated) => validated,
                Err(message) => {
                    bridge.set_new_project_error(SharedString::from(message));
                    return;
                }
            };

            let result =
                match launcher.create_project(&validated.project_dir, template.to_template()) {
                    Ok(result) => result,
                    Err(err) => {
                        bridge.set_new_project_error(SharedString::from(format!(
                            "Could not create the project:\n{err}"
                        )));
                        return;
                    }
                };

            let created_dir = result
                .project
                .as_ref()
                .map(|entry| PathBuf::from(&entry.path))
                .unwrap_or(validated.project_dir);
            let created_name = result
                .project
                .as_ref()
                .map(|entry| entry.name.clone())
                .unwrap_or(validated.name);

            // Scaffolding succeeded; close the dialog before spawning so a spawn
            // failure surfaces against a clean editor (the project exists either
            // way and is now in recents).
            bridge.set_new_project_error(SharedString::from(""));
            bridge.set_new_project_dialog_open(false);

            if let Err(err) = spawn_editor_for_project(&created_dir) {
                push_console_error(
                    &window,
                    &host,
                    format!("Failed to open the new project in a new editor window: {err}"),
                    "project",
                );
            } else {
                push_console_info(
                    &window,
                    &host,
                    format!("Created {created_name} and opened it in a new editor window."),
                    "project",
                );
            }
            refresh_recent_project_rows(&window, &launcher);
        }
    });

    // File > Recent Projects > <entry>. Re-validates the recorded path (a recents
    // entry can go stale if the project moved); a now-invalid entry is reported
    // and pruned. Re-opening the project already open is a no-op info line.
    // Otherwise records the open and spawns a new editor window like Open Project.
    bridge.on_file_open_recent_project({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let launcher = Rc::clone(launcher);
        let project_root = Rc::clone(project_root);
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let path = PathBuf::from(path.to_string());
            if launcher.validate_project_path(&path)
                != acacia_editor::recent::RecentProjectStatus::Valid
            {
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Info)
                    .set_title("Open Recent Project")
                    .set_description(format!(
                        "This project is no longer available:\n{}\n\nIt has been removed from \
                         Recent Projects.",
                        path.display()
                    ))
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
                if let Err(err) = launcher.prune_unavailable_recent_projects() {
                    eprintln!("acacia-editor-shell: pruning recents failed: {err}");
                }
                refresh_recent_project_rows(&window, &launcher);
                return;
            }
            if project_path_matches_current(&path, project_root.as_path()) {
                push_console_info(
                    &window,
                    &host,
                    "Project is already open.".to_string(),
                    "project",
                );
                return;
            }
            let opened_name = match launcher.open_project(&path) {
                Ok(result) => result
                    .project
                    .as_ref()
                    .map(|entry| entry.name.clone())
                    .unwrap_or_else(|| path.display().to_string()),
                Err(err) => {
                    // Validation passed above, so a failure here is unexpected;
                    // report it and bail rather than spawning a doomed window.
                    push_console_error(
                        &window,
                        &host,
                        format!("Could not open recent project: {err}"),
                        "project",
                    );
                    refresh_recent_project_rows(&window, &launcher);
                    return;
                }
            };
            if let Err(err) = spawn_editor_for_project(&path) {
                push_console_error(
                    &window,
                    &host,
                    format!("Failed to open a new editor window: {err}"),
                    "project",
                );
            } else {
                push_console_info(
                    &window,
                    &host,
                    format!("Opened {opened_name} in a new editor window."),
                    "project",
                );
            }
            refresh_recent_project_rows(&window, &launcher);
        }
    });

    // File > Clear Recent Projects. Empties the persisted list and refreshes the
    // menu rows.
    bridge.on_file_clear_recent_projects({
        let weak = window.as_weak();
        let launcher = Rc::clone(launcher);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = launcher.clear_recent_projects() {
                eprintln!("acacia-editor-shell: clearing recents failed: {err}");
            }
            refresh_recent_project_rows(&window, &launcher);
        }
    });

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
                .set_hierarchy_selected_ids(string_model(Vec::new()));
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

    // Enter play mode: serialize the current authoring scene (unsaved edits
    // included) and load it into the runtime backend. Bypasses `run_command`
    // (like the profiler callbacks) -- play is engine control, not an undoable
    // edit, and must not emit World hints that would fight the play display.
    bridge.on_enter_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let project_root = Rc::clone(project_root);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = enter_play(
                &window,
                &host,
                &backend,
                &playing,
                &paused,
                project_root.as_path(),
            ) {
                push_console_error(&window, &host, err, "play");
            }
        }
    });

    // Exit play mode: tear the session down, return to edit mode, and restore the
    // authoring scene in the viewport (the reflect loop re-enables now).
    bridge.on_exit_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let play_view_frame_requests = Rc::clone(play_view_frame_requests);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = exit_play(
                &window,
                &host,
                &backend,
                &playing,
                &paused,
                &renderer,
                &play_renderer,
                &play_view_frame_requests,
            ) {
                push_console_error(&window, &host, err, "play");
            }
        }
    });

    // Toggle pause while play mode owns the viewport. A no-op in edit mode. The
    // render timer reads `paused` and stops stepping the runtime; the last frame
    // stays on screen. No backend call -- the play backend has no pause concept;
    // not stepping IS pausing.
    bridge.on_pause_play({
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !*playing.borrow() {
                return;
            }
            let now = {
                let mut paused = paused.borrow_mut();
                *paused = !*paused;
                *paused
            };
            sync_play_state_surfaces(&window, true, now);
        }
    });

    // Advance the paused runtime by exactly one fixed simulation frame. A no-op
    // unless play mode is both active and paused. Runs one tick of the same
    // `step_play_world` body the render timer runs while playing, then loads the
    // stepped scene into both viewports and requests a single frame so the next
    // timer tick presents exactly that one advanced frame.
    bridge.on_step_frame({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let play_view_frame_requests = Rc::clone(play_view_frame_requests);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !play_can_step_one(*playing.borrow(), *paused.borrow()) {
                return;
            }
            let scale = window.window().scale_factor();
            let (play_w_log, play_h_log) = play_view_size_from_surfaces(&window);
            let play_surface = ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
            let play_render_surface = play_view_render_metrics(&window, play_surface);

            // Advance one runtime frame. `step_play_world` drops play mode if the
            // session died.
            let (stepped_scene, step_error) = step_play_world(
                &window,
                &host,
                &backend,
                &playing,
                &paused,
                play_render_surface,
            );
            if let Some(err) = step_error {
                push_console_error(&window, &host, err, "play");
            }
            // Load the stepped transforms into both renderers so the next timer
            // tick (which won't reload while play mode owns the viewport) presents
            // them, then request a single frame on each visible viewport.
            if let Some(scene) = stepped_scene.as_ref() {
                if let Err(err) = renderer.borrow_mut().reload_world(scene) {
                    push_console_error(
                        &window,
                        &host,
                        format!("step world reload failed: {err}"),
                        "play",
                    );
                }
                if let Err(err) = play_renderer.borrow_mut().reload_runtime_world(scene) {
                    push_console_error(
                        &window,
                        &host,
                        format!("step play view reload failed: {err}"),
                        "play",
                    );
                }
            }
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            request_viewport_frames(&play_view_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    // Build the project's C# scripts on a background thread, surfacing progress in
    // the Tasks panel. Bypasses `run_command`: the work is off-thread, so the job
    // is enqueued/started here and resolved later by the viewport timer's drain of
    // the build channel. A second request while one is in flight is a silent no-op.
    bridge.on_build_scripts({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };

            // Enqueue + start the job and gather the build params on the UI thread.
            // The guard prevents a second concurrent `dotnet build`.
            let (job_id, params) = {
                let mut host = host.borrow_mut();
                let service = host.service_mut();
                if service.has_active_build_scripts_job() {
                    return;
                }
                let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
                service.start_job(job_id);
                let params = project::prepare_build_scripts_params(service.project_path());
                (job_id, params)
            };

            match params {
                Ok(params) => {
                    set_is_building_surfaces(&window, true);
                    // Register the cancel handle for this build BEFORE spawning the
                    // worker, so a cancel click is never raced by a missing handle.
                    // The worker and the cancel handler share it (Arc-backed).
                    let cancel = BuildCancelHandle::new();
                    *active_build.borrow_mut() = Some((job_id, cancel.clone()));
                    let snapshot = host.borrow().service().snapshot();
                    sync_hints_surfaces(&window, &snapshot, &[EditorRefreshHint::Jobs]);
                    spawn_build_scripts_thread(build_tx.clone(), job_id, params, cancel);
                }
                Err(error) => {
                    // No project open / invalid path: fail the job immediately and
                    // sync without touching the building flag (no thread spawned).
                    run_command(&host, &window, move |service| {
                        let kind = service
                            .apply_script_build_result(Err(error))
                            .error_kind
                            .unwrap_or(EditorCommandErrorKind::ExternalTool);
                        service.fail_job(job_id, kind, "Script build failed.")
                    });
                }
            }
        }
    });

    // Cancel a running background job from the Tasks panel. Today only the Build
    // Scripts job is cancellable: trip its shared cancel handle (which kills the
    // live `dotnet` process), flip the job to Cancelled immediately (the row's
    // cancel button disappears at once), clear the building flag, log an info
    // line, and re-sync the Jobs + Console surfaces. The worker thread will later
    // observe the kill and send a `Cancelled` completion, which the timer drain
    // treats as a no-op over the already-terminal job (see the drain race guard).
    bridge.on_cancel_job({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let active_build = Rc::clone(active_build);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let job_id = EditorJobId::from_u64(id as u64);

            // Trip the cancel handle if this is the in-flight build. Taking the
            // entry out of the slot here makes a double-click a harmless no-op and
            // means the later `Cancelled` drain finds nothing to clear.
            let cancelled_build = {
                let mut slot = active_build.borrow_mut();
                match slot.as_ref() {
                    Some((active_id, handle)) if *active_id == job_id => {
                        handle.cancel();
                        *slot = None;
                        true
                    }
                    _ => false,
                }
            };

            // Flip the job to Cancelled now (status changes, button vanishes) and
            // clear the building flag so the toolbar/affordances settle even before
            // the worker's killed process unwinds.
            {
                let mut host = host.borrow_mut();
                host.service_mut().cancel_job(job_id);
            }
            if cancelled_build {
                set_is_building_surfaces(&window, false);
                push_console_info(
                    &window,
                    &host,
                    "Script build cancelled.".to_string(),
                    "scripting",
                );
            }
            let snapshot = host.borrow().service().snapshot();
            sync_hints_surfaces(
                &window,
                &snapshot,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        }
    });

    // Drop every terminal task (done / failed / cancelled) from the Tasks panel.
    bridge.on_clear_finished_jobs({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.clear_finished_jobs());
        }
    });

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

    bridge.on_create_ui_document({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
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

    // Instantiate the selected node-asset into the scene. When exactly one node is
    // selected it becomes the parent; otherwise the instance is created as a root.
    // On success the new node is selected and the world is refreshed so it appears
    // in the hierarchy and viewport. The menu entry is gated on a Node File asset.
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
            if asset_path.is_empty() || asset_kind != "Node File" {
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
    // assets ("Node File") instantiate -- under the dropped-on node, as one
    // undoable command; any other asset kind is rejected with a console note and
    // no scene mutation. This mirrors the menu-driven `on_instantiate_node_asset`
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
            if asset_kind != "Node File" {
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

    bridge.on_clear_console({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| service.clear_console());
        }
    });

    // Run a console command against the viewport's preview world, echoing the
    // command and its result into the same console the engine logs feed.
    bridge.on_submit_command({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let weak = window.as_weak();
        move |input| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let input = input.trim().to_string();
            if input.is_empty() {
                return;
            }
            let result = renderer.borrow_mut().execute_command(&input);
            {
                let mut host = host.borrow_mut();
                host.service_mut()
                    .push_console_entry(ConsoleEntry::info(format!("> {input}"), "command"));
                match result {
                    CommandResult::Ok(Some(msg)) => host
                        .service_mut()
                        .push_console_entry(ConsoleEntry::info(msg, "command")),
                    CommandResult::Ok(None) => {}
                    CommandResult::Error(err) => host
                        .service_mut()
                        .push_console_entry(ConsoleEntry::error(err, "command")),
                }
            }
            sync_console(&window, &host);
        }
    });

    // Profiler panel actions. These mutate shell-local UI state (or the live
    // engine's profiler config) only; the next timer tick re-syncs the panel, so
    // unlike the editor actions above they do not go through `run_command`.

    // Pin the detail view to the clicked frame and stop following live.
    bridge.on_select_frame({
        let profiler_ui = Rc::clone(profiler_ui);
        move |frame| {
            let mut ui = profiler_ui.borrow_mut();
            ui.selected = Some(frame.max(0) as u64);
            ui.follow_live = false;
        }
    });

    bridge.on_toggle_follow_live({
        let profiler_ui = Rc::clone(profiler_ui);
        move |on| {
            profiler_ui.borrow_mut().follow_live = on;
        }
    });

    bridge.on_toggle_profiling({
        let profiler_ui = Rc::clone(profiler_ui);
        let renderer = Rc::clone(renderer);
        move |on| {
            profiler_ui.borrow_mut().enabled = on;
            renderer.borrow_mut().set_profiling_enabled(on);
        }
    });

    // Export the captured frames as a Chrome/Perfetto trace via a native save
    // dialog, mirroring the asset Move flow.
    bridge.on_export_trace({
        let renderer = Rc::clone(renderer);
        move || {
            let Some(picked) = rfd::FileDialog::new()
                .set_file_name("profile.json")
                .save_file()
            else {
                return;
            };
            let trace = renderer.borrow().export_trace();
            if let Err(err) = std::fs::write(&picked, trace) {
                eprintln!(
                    "acacia-editor-shell: failed to write trace to {}: {err}",
                    picked.display()
                );
            }
        }
    });
}

/// Drag interaction the viewport mouse is currently driving.
#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Orbit,
    Pan,
    Look,
    /// Dragging a transform-gizmo axis handle; viewport-moved drives the
    /// selected node's transform instead of the camera.
    Gizmo,
}

/// UI-thread input state for the viewport camera: the active mouse drag, whether
/// the right button is held (which gates WASD/QE freelook, Unity-style), the last
/// cursor position for delta tracking, and the currently held fly keys.
#[derive(Default)]
struct ViewportInput {
    active: Option<DragMode>,
    right_down: bool,
    last: Option<(f32, f32)>,
    held_keys: HashSet<String>,
    /// Mouse buttons currently held over the viewport while playing, forwarded to
    /// the running game each pointer event as `Mouse/<name>` control names.
    play_buttons: Vec<String>,
    /// Keyboard controls currently held from Play View focus, forwarded to the
    /// runtime backend without sharing the editor camera's WASD/QE fly state.
    play_keys: Vec<String>,
}

impl ViewportInput {
    /// Camera-space freelook direction from the held keys, or zero when the right
    /// button is not held. x=right, y=up, z=back (so W = forward = -Z).
    fn fly_dir(&self) -> Vec3 {
        if !self.right_down {
            return Vec3::ZERO;
        }
        let mut dir = Vec3::ZERO;
        if self.held_keys.contains("w") {
            dir.z -= 1.0;
        }
        if self.held_keys.contains("s") {
            dir.z += 1.0;
        }
        if self.held_keys.contains("a") {
            dir.x -= 1.0;
        }
        if self.held_keys.contains("d") {
            dir.x += 1.0;
        }
        if self.held_keys.contains("e") {
            dir.y += 1.0;
        }
        if self.held_keys.contains("q") {
            dir.y -= 1.0;
        }
        dir
    }
}

/// Apply a toolbar transform-tool index to the renderer and return the
/// normalized index actually applied (the toolbar highlight binds to it):
/// 0 = Select (gizmo hidden, click picks only), 1 = Move, 2 = Rotate, 3 = Scale.
/// Unknown values clamp to Move so the toolbar and renderer never disagree.
fn apply_transform_tool(renderer: &Rc<RefCell<ViewportRenderer>>, tool: i32) -> i32 {
    let mut renderer = renderer.borrow_mut();
    match tool {
        0 => {
            renderer.set_gizmo_visible(false);
            0
        }
        2 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Rotate);
            2
        }
        3 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Scale);
            3
        }
        _ => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Move);
            1
        }
    }
}

fn play_button_name(button: &str) -> Option<&'static str> {
    match button {
        "left" => Some("leftButton"),
        "right" => Some("rightButton"),
        "middle" => Some("middleButton"),
        _ => None,
    }
}

fn update_play_buttons(input: &mut ViewportInput, button: &str, kind: &str) -> Vec<String> {
    if let Some(name) = play_button_name(button) {
        if kind == "down" {
            if !input.play_buttons.iter().any(|held| held == name) {
                input.play_buttons.push(name.to_string());
            }
        } else {
            input.play_buttons.retain(|held| held != name);
        }
    }
    input.play_buttons.clone()
}

fn play_key_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if text == " " {
            return Some("Space".to_string());
        }
        return None;
    }
    if trimmed.len() == 1 {
        let ch = trimmed.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some(ch.to_ascii_uppercase().to_string());
        }
        if ch.is_ascii_digit() {
            return Some(format!("Alpha{ch}"));
        }
    }
    let mapped = match trimmed {
        "Return" | "Enter" => "Enter",
        "Escape" | "Esc" => "Escape",
        "Tab" => "Tab",
        "Backspace" => "Backspace",
        "Left" | "ArrowLeft" => "ArrowLeft",
        "Right" | "ArrowRight" => "ArrowRight",
        "Up" | "ArrowUp" => "ArrowUp",
        "Down" | "ArrowDown" => "ArrowDown",
        other => other,
    };
    Some(mapped.to_string())
}

fn frame_viewport_selection(
    renderer: &Rc<RefCell<ViewportRenderer>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let framed = renderer.borrow_mut().frame_selected();
    if !framed {
        renderer.borrow_mut().frame_origin();
    }
    request_viewport_frames(viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
}

/// Wire the viewport's pointer/scroll/key callbacks (declared on the
/// [`EditorBridge`] global) to the editor camera, using the Unity scene-view
/// bindings: Alt+LMB orbit, MMB pan, wheel zoom, RMB look, RMB+WASD/QE fly, F
/// frame.
fn wire_viewport_input(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    input: &Rc<RefCell<ViewportInput>>,
    playing: &Rc<RefCell<bool>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();

    // Toolbar transform-tool segmented group → renderer gizmo tool + visibility.
    // Normalizes the index and writes it back so the toolbar highlight matches.
    bridge.on_set_tool({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |tool| {
            let applied = apply_transform_tool(&renderer, tool);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            if let Some(window) = weak.upgrade() {
                window.global::<EditorBridge>().set_active_tool(applied);
            }
        }
    });

    bridge.on_viewport_pointer({
        let input = Rc::clone(input);
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |button, kind, alt, shift, control, x, y| {
            // Slint reports pointer positions in panel-logical pixels, but
            // picking, gizmo handles, and the play backend's screen size all
            // live in the render buffer's device-pixel space. Map once here;
            // camera-drag deltas below keep the logical coordinates so drag
            // sensitivity is display-independent.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let bridge = window.global::<EditorBridge>();
                    let r = renderer.borrow();
                    panel_point_to_buffer_px(
                        bridge.get_viewport_px_width(),
                        bridge.get_viewport_px_height(),
                        window.window().scale_factor(),
                        r.width(),
                        r.height(),
                        x,
                        y,
                    )
                }
                None => (x, y),
            };
            // While playing, the click belongs to the running game: update the
            // held-button set and forward the pointer to the play backend instead
            // of selecting / driving the editor camera.
            if *playing.borrow() {
                let buttons = {
                    let mut input = input.borrow_mut();
                    let name = match button.as_str() {
                        "left" => Some("leftButton"),
                        "right" => Some("rightButton"),
                        "middle" => Some("middleButton"),
                        _ => None,
                    };
                    if let Some(name) = name {
                        if kind.as_str() == "down" {
                            if !input.play_buttons.iter().any(|held| held == name) {
                                input.play_buttons.push(name.to_string());
                            }
                        } else {
                            input.play_buttons.retain(|held| held != name);
                        }
                    }
                    input.play_buttons.clone()
                };
                let _ = play_backend.borrow_mut().send_pointer(bx, by, &buttons);
                return;
            }
            if kind.as_str() == "down" {
                // Plain left-click (no Alt, edit mode): first try to grab a
                // transform-gizmo handle; if none is under the cursor, select the
                // node there instead. A grabbed handle starts a Gizmo drag and
                // suppresses the camera-drag bookkeeping below.
                if button.as_str() == "left" && !alt && !*playing.borrow() {
                    let start = selected_transform(&host);
                    let grabbed = match start {
                        Some(start) => renderer
                            .borrow_mut()
                            .try_begin_gizmo_drag(bx as f64, by as f64, start),
                        None => false,
                    };
                    if grabbed {
                        request_viewport_frames(
                            &viewport_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                        let mut input = input.borrow_mut();
                        input.active = Some(DragMode::Gizmo);
                        input.last = Some((x, y));
                        return;
                    }
                    let picked = renderer.borrow().pick_node_at(bx, by);
                    if let Some(window) = weak.upgrade() {
                        // Cmd maps to `control` on macOS; either modifier means
                        // "add to / remove from the existing multi-selection"
                        // since 3D space has no row order to range-select over.
                        let additive = shift || control;
                        if additive {
                            let bridge = window.global::<EditorBridge>();
                            let active = host.borrow().service().snapshot().selected_node_id;
                            let base = effective_selection(&window, &active);
                            let next = viewport_selection_toggle(picked.as_deref(), &base, true);
                            // An additive click on empty space keeps the current
                            // selection; only update when membership changed.
                            if next != base {
                                let next_active =
                                    active_after_selection(&next, picked.as_deref().unwrap_or(""));
                                bridge.set_hierarchy_selected_ids(string_model(next.clone()));
                                let mut ordered = vec![next_active.clone()];
                                ordered.extend(
                                    next.into_iter().filter(|node_id| node_id != &next_active),
                                );
                                run_command(&host, &window, move |service| {
                                    service.select_nodes(&ordered)
                                });
                            }
                        } else if let Some(node_id) = picked {
                            // Plain click replaces the selection with the picked
                            // node; empty space leaves the selection untouched
                            // (today's behavior).
                            run_command(&host, &window, move |service| {
                                service.select_node(&node_id)
                            });
                        }
                    }
                }
                let mut input = input.borrow_mut();
                input.active = match button.as_str() {
                    "right" => {
                        input.right_down = true;
                        Some(DragMode::Look)
                    }
                    "middle" => Some(DragMode::Pan),
                    "left" if alt => Some(DragMode::Orbit),
                    _ => None,
                };
                input.last = None;
            } else {
                // up / cancel: end any drag (including a gizmo drag).
                renderer.borrow_mut().end_gizmo_drag();
                request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
                let mut input = input.borrow_mut();
                input.active = None;
                input.right_down = false;
                input.last = None;
            }
        }
    });

    bridge.on_viewport_moved({
        let input = Rc::clone(input);
        let renderer = Rc::clone(renderer);
        let host = Rc::clone(host);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |x, y| {
            // Same logical-to-buffer mapping as the pointer handler: absolute
            // positions (gizmo drags, play forwarding) need buffer pixels,
            // while the camera-drag deltas below stay in logical pixels.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let bridge = window.global::<EditorBridge>();
                    let r = renderer.borrow();
                    panel_point_to_buffer_px(
                        bridge.get_viewport_px_width(),
                        bridge.get_viewport_px_height(),
                        window.window().scale_factor(),
                        r.width(),
                        r.height(),
                        x,
                        y,
                    )
                }
                None => (x, y),
            };
            // While playing, forward cursor motion (with any held buttons) to the
            // running game rather than the editor camera.
            if *playing.borrow() {
                let buttons = input.borrow().play_buttons.clone();
                let _ = play_backend.borrow_mut().send_pointer(bx, by, &buttons);
                return;
            }
            // A gizmo drag uses the absolute cursor position (not a delta) and
            // drives the selected node's transform rather than the camera.
            if input.borrow().active == Some(DragMode::Gizmo) {
                let (transform, id) = {
                    let renderer = renderer.borrow();
                    (
                        renderer.gizmo_drag_to(bx as f64, by as f64),
                        renderer.selected_node_id().map(str::to_string),
                    )
                };
                if let (Some(tv), Some(id), Some(window)) = (transform, id, weak.upgrade()) {
                    run_command(&host, &window, move |service| {
                        service.set_node_transform(&id, tv.position, tv.rotation, tv.scale)
                    });
                }
                input.borrow_mut().last = Some((x, y));
                return;
            }

            let (mode, dx, dy) = {
                let mut input = input.borrow_mut();
                let Some(mode) = input.active else {
                    return;
                };
                let (dx, dy) = match input.last {
                    Some((lx, ly)) => (x - lx, y - ly),
                    None => (0.0, 0.0),
                };
                input.last = Some((x, y));
                (mode, dx, dy)
            };
            if dx == 0.0 && dy == 0.0 {
                return;
            }
            match mode {
                DragMode::Orbit => renderer.borrow_mut().orbit_view(dx, dy),
                DragMode::Pan => renderer.borrow_mut().pan_view(dx, dy),
                DragMode::Look => renderer.borrow_mut().look_view(dx, dy),
                // Gizmo drags are handled above; never reaches the camera.
                DragMode::Gizmo => {}
            }
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_scroll({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        move |dy| {
            renderer.borrow_mut().zoom_view(dy);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_frame_selected({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        move || {
            frame_viewport_selection(&renderer, &viewport_frame_requests);
        }
    });

    bridge.on_viewport_key({
        let input = Rc::clone(input);
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |text, pressed| {
            let key = text.to_lowercase();
            if key == "f" {
                if pressed {
                    frame_viewport_selection(&renderer, &viewport_frame_requests);
                }
                return;
            }
            // Unity transform-tool hotkeys (Q/W/E/R), but only when not flying —
            // while the right button is held Q/W/E/R mean fly, not tool switch.
            // Keep the toolbar's segmented highlight in sync by writing the
            // applied tool index back onto the bridge.
            if pressed && !input.borrow().right_down {
                let tool = match key.as_str() {
                    "q" => Some(0),
                    "w" => Some(1),
                    "e" => Some(2),
                    "r" => Some(3),
                    _ => None,
                };
                if let Some(tool) = tool {
                    let applied = apply_transform_tool(&renderer, tool);
                    request_viewport_frames(
                        &viewport_frame_requests,
                        VIEWPORT_SINGLE_FRAME_REQUEST,
                    );
                    if let Some(window) = weak.upgrade() {
                        window.global::<EditorBridge>().set_active_tool(applied);
                    }
                }
            }
            let mut input = input.borrow_mut();
            if pressed {
                input.held_keys.insert(key);
            } else {
                input.held_keys.remove(&key);
            }
        }
    });

    bridge.on_play_view_pointer({
        let input = Rc::clone(input);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |button, kind, x, y| {
            if !*playing.borrow() {
                return;
            }
            let (bx, by) = match weak.upgrade() {
                Some(window) => play_view_point_to_buffer_px(&window, x, y),
                None => (x, y),
            };
            let buttons = {
                let mut input = input.borrow_mut();
                update_play_buttons(&mut input, button.as_str(), kind.as_str())
            };
            let _ = play_backend.borrow_mut().send_pointer(bx, by, &buttons);
        }
    });

    bridge.on_play_view_moved({
        let input = Rc::clone(input);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |x, y| {
            if !*playing.borrow() {
                return;
            }
            let (bx, by) = match weak.upgrade() {
                Some(window) => play_view_point_to_buffer_px(&window, x, y),
                None => (x, y),
            };
            let buttons = input.borrow().play_buttons.clone();
            let _ = play_backend.borrow_mut().send_pointer(bx, by, &buttons);
        }
    });

    bridge.on_play_view_key({
        let input = Rc::clone(input);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        move |text, pressed| {
            if !*playing.borrow() {
                return;
            }
            let Some(key) = play_key_name(text.as_str()) else {
                return;
            };
            let keys = {
                let mut input = input.borrow_mut();
                if pressed {
                    if !input.play_keys.iter().any(|held| held == &key) {
                        input.play_keys.push(key);
                    }
                } else {
                    input.play_keys.retain(|held| held != &key);
                }
                input.play_keys.clone()
            };
            let _ = play_backend.borrow_mut().send_input(&keys);
        }
    });
}

/// The selected node's local transform (for seeding a gizmo drag), read from the
/// host snapshot. `None` when nothing is selected.
fn selected_transform(host: &Rc<RefCell<EditorHost>>) -> Option<TransformValues> {
    let snapshot = host.borrow().service().snapshot();
    let id = snapshot.selected_node_id.clone();
    if id.is_empty() {
        return None;
    }
    snapshot
        .scene_nodes
        .iter()
        .find(|node| node.id == id)
        .map(|node| TransformValues {
            position: node.position,
            rotation: node.rotation,
            scale: node.scale,
        })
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
    let set = id_vec(&window.global::<EditorBridge>().get_hierarchy_selected_ids());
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

/// Convert an absolute path chosen via the native dialog into a project-relative,
/// forward-slashed string, or None if it falls outside `project_root`.
/// Pick a collision-free asset stem under the fixed target `folder` (the
/// prefix-less stored form, e.g. `"materials"`). The "Create" menu calls
/// `service.create_*` with a default name, and none of those methods uniquify --
/// a name clash returns `AssetPathExists`. This scans the registered `assets`
/// for immediate children of `folder` and returns the first of `base`, `base2`,
/// `base3`, ... whose stem is unused. Comparison is case-insensitive so the
/// default name does not clash on case-insensitive filesystems.
fn unique_asset_stem(assets: &[AssetEntry], folder: &str, base: &str) -> String {
    let prefix = format!("assets/{folder}/");
    let taken: std::collections::HashSet<String> = assets
        .iter()
        .filter_map(|asset| asset.path.strip_prefix(&prefix))
        .filter(|rest| !rest.contains('/'))
        .map(|file| {
            file.rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or(file)
                .to_ascii_lowercase()
        })
        .collect();
    let mut index = 1u32;
    loop {
        let candidate = if index == 1 {
            base.to_string()
        } else {
            format!("{base}{index}")
        };
        if !taken.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

/// Normalize a node name into a valid node-asset file stem: drop the path /
/// extension separators (`/`, `\`, `.`) the asset writer would choke on, collapse
/// the surrounding whitespace, and fall back to `"NodeAsset"` when nothing usable
/// remains. The caller still uniquifies the result against `assets/node-assets/`.
fn node_asset_stem(node_name: &str) -> String {
    let cleaned: String = node_name
        .chars()
        .filter(|ch| !matches!(ch, '/' | '\\' | '.'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "NodeAsset".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Pick a collision-free folder name under `parent` (prefix-less stored form).
/// New folders are derived from asset paths, so this scans the registered
/// `assets` for the immediate child folder segments of `parent` and returns the
/// first of `base`, `base2`, ... that is unused (case-insensitive).
fn unique_folder_name(assets: &[AssetEntry], parent: &str, base: &str) -> String {
    let taken: std::collections::HashSet<String> = assets
        .iter()
        .filter_map(|asset| immediate_child_folder(parent, &asset_parent_folder(&asset.path)))
        .filter_map(|child| {
            child
                .rsplit_once('/')
                .map(|(_, name)| name.to_string())
                .or(Some(child))
        })
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mut index = 1u32;
    loop {
        let candidate = if index == 1 {
            base.to_string()
        } else {
            format!("{base}{index}")
        };
        if !taken.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

fn project_relative_path(project_root: &Path, picked: &Path) -> Option<String> {
    picked
        .strip_prefix(project_root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

/// Resolve the project-relative argument for "Open World" from a file the user
/// picked. Unlike asset import (which falls back to the absolute path so the
/// service can reject it with a console error), opening a world rejects an
/// outside-project pick up front and returns the message the console shows, so
/// the picked path never reaches `open_scene` as an un-canonicalizable absolute.
fn world_open_argument(project_root: &Path, picked: &Path) -> Result<String, String> {
    project_relative_path(project_root, picked).ok_or_else(|| {
        format!(
            "Open world failed: {} is outside the project.",
            picked.display()
        )
    })
}

/// The file name to seed the "Save World As" dialog with. Uses the current
/// document's file name (the last path segment of its project-relative path),
/// falling back to the default untitled world name when no document is open.
fn save_world_as_filename_seed(document_path: Option<&str>) -> String {
    document_path
        .map(|path| path.replace('\\', "/"))
        .and_then(|path| {
            path.rsplit('/')
                .next()
                .map(str::to_string)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "untitled.acacia".to_string())
}

fn loaded_project_root(host: &Rc<RefCell<EditorHost>>) -> Option<PathBuf> {
    let path = host.borrow().service().project_path().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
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
    host.set_component_manifest(build_builtin_manifest());
    Ok(host)
}

/// The project-settings categories the Project Settings inspector renders, one
/// per settings provider the shell links. editor-core stays decoupled from the
/// provider crates and is handed this concrete `(key, label, schema)` list at
/// construction; each entry's `key`/`label` come from the provider's
/// `SettingsProvider::KEY`/`DISPLAY_NAME` and its `schema()` describes the
/// editable fields.
///
/// Each provider crate is a shell dependency so its `(key, label, schema)` can
/// be injected here; `acacia-input` (`InputSettings`) and `acacia-navigation`
/// (`NavigationConfig`) are linked solely for their settings categories. Terrain
/// has no Rust provider. Order: Player first (the most-edited category), then the
/// rest roughly by domain.
///
/// `NavigationConfig` does not override `SettingsProvider::schema()` (it returns
/// the empty default), so its category currently renders no editable fields --
/// the same situation as `Physics2DConfig`. It is still injected so the editor
/// and runtime register the same set of providers; the section gains fields once
/// the provider supplies a schema.
fn project_settings_categories() -> Vec<SettingsCategory> {
    use acacia_app::SettingsProvider as _;
    vec![
        SettingsCategory::new(
            acacia_app::PlayerConfig::KEY,
            acacia_app::PlayerConfig::DISPLAY_NAME,
            acacia_app::PlayerConfig::schema(),
        ),
        SettingsCategory::new(
            acacia_app::LayerSettings::KEY,
            acacia_app::LayerSettings::DISPLAY_NAME,
            acacia_app::LayerSettings::schema(),
        ),
        SettingsCategory::new(
            acacia_physics::PhysicsConfig::KEY,
            acacia_physics::PhysicsConfig::DISPLAY_NAME,
            acacia_physics::PhysicsConfig::schema(),
        ),
        SettingsCategory::new(
            acacia_physics2d::Physics2DConfig::KEY,
            acacia_physics2d::Physics2DConfig::DISPLAY_NAME,
            acacia_physics2d::Physics2DConfig::schema(),
        ),
        SettingsCategory::new(
            acacia_audio::AudioConfig::KEY,
            acacia_audio::AudioConfig::DISPLAY_NAME,
            acacia_audio::AudioConfig::schema(),
        ),
        SettingsCategory::new(
            acacia_input::InputSettings::KEY,
            acacia_input::InputSettings::DISPLAY_NAME,
            acacia_input::InputSettings::schema(),
        ),
        SettingsCategory::new(
            acacia_navigation::NavigationConfig::KEY,
            acacia_navigation::NavigationConfig::DISPLAY_NAME,
            acacia_navigation::NavigationConfig::schema(),
        ),
    ]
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/audio-core")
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
    use super::{
        active_after_selection, array_path_from_field_key, component_array_op_from,
        compute_selection, encode_png, node_asset_stem, panel_point_to_buffer_px, parse_labels,
        parse_live_route, play_can_step_one, play_should_step, play_view_render_metrics_for_aspect,
        project_path_matches_current, project_relative_path, project_settings_categories,
        reparent_mark_status, save_world_as_filename_seed, unique_asset_stem, unique_folder_name,
        viewport_selection_toggle, world_open_argument, AssetEntry, ComponentArrayOp,
        EditorRefreshHint, EditorService, LiveRoute, PlayAction, ViewportSurfaceMetrics,
    };
    use std::path::{Path, PathBuf};

    fn asset_at(path: &str) -> AssetEntry {
        AssetEntry::new(format!("id-{path}"), "name", "TextAsset", path)
    }

    #[test]
    fn unique_asset_stem_uses_base_when_folder_is_empty() {
        assert_eq!(unique_asset_stem(&[], "materials", "Material"), "Material");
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
    fn parse_live_route_recognizes_render_and_play() {
        assert!(matches!(
            parse_live_route(
                r#"{"api":"Acacia.Editor.Live.RenderFrame","arguments":{"width":320,"height":180}}"#
            ),
            Some(LiveRoute::RenderFrame {
                width: Some(320),
                height: Some(180)
            })
        ));
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.Live.Play","arguments":{"action":"enter"}}"#),
            Some(LiveRoute::Play(PlayAction::Enter))
        ));
        // `action` defaults to a read-only `state` query when omitted.
        assert!(matches!(
            parse_live_route(r#"{"api":"Acacia.Editor.Live.Play"}"#),
            Some(LiveRoute::Play(PlayAction::State))
        ));
        // A generic host route is not a live route (it falls through to dispatch).
        assert!(parse_live_route(r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#).is_none());
        // Malformed input is not a live route either.
        assert!(parse_live_route("not json").is_none());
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
    fn fixed_play_aspect_uses_stable_render_resolution() {
        let visible = Some(ViewportSurfaceMetrics {
            device_width: 1565,
            device_height: 880,
        });
        assert_eq!(
            play_view_render_metrics_for_aspect(1, visible).map(|metrics| metrics.size()),
            Some((1280, 720))
        );
        assert_eq!(
            play_view_render_metrics_for_aspect(2, visible).map(|metrics| metrics.size()),
            Some((1024, 768))
        );
        assert_eq!(
            play_view_render_metrics_for_aspect(0, visible).map(|metrics| metrics.size()),
            Some((1565, 880))
        );
        assert_eq!(play_view_render_metrics_for_aspect(1, None), None);
    }

    #[test]
    fn play_step_gates_separate_running_from_paused() {
        // The timer steps only while play mode is active and not paused; pausing
        // withholds the step, and edit mode never steps.
        assert!(play_should_step(true, false), "running play mode advances");
        assert!(!play_should_step(true, true), "paused play mode holds");
        assert!(!play_should_step(false, false), "edit mode never steps");
        assert!(
            !play_should_step(false, true),
            "paused flag is inert in edit mode"
        );

        // A single Step advances exactly when play mode is active AND paused, so
        // it never races the timer's own per-tick step.
        assert!(play_can_step_one(true, true), "step advances while paused");
        assert!(
            !play_can_step_one(true, false),
            "no manual step while running"
        );
        assert!(!play_can_step_one(false, true), "no step in edit mode");
        assert!(!play_can_step_one(false, false), "no step in edit mode");

        // The two gates are mutually exclusive while play mode is active: the
        // runtime is either stepped by the clock or by hand, never both.
        for paused in [false, true] {
            assert!(
                !(play_should_step(true, paused) && play_can_step_one(true, paused)),
                "clock-step and manual-step must not both be live (paused={paused})"
            );
        }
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
        let root = PathBuf::from("/projects/audio-core");
        let picked = root.join("assets/x.wav");
        assert_eq!(
            project_relative_path(&root, &picked),
            Some("assets/x.wav".to_string())
        );
    }

    #[test]
    fn project_relative_path_rejects_paths_outside_the_project() {
        let root = PathBuf::from("/projects/audio-core");
        let picked = Path::new("/elsewhere/x.wav");
        assert_eq!(project_relative_path(&root, picked), None);
    }

    #[test]
    fn project_relative_path_joins_nested_subdirectories() {
        let root = PathBuf::from("/projects/audio-core");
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
            save_world_as_filename_seed(Some("scene.acacia")),
            "scene.acacia"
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

    /// Slice the `wire_floating_action_forwarders` body out of `main.rs`.
    fn forwarder_block(main_src: &str) -> &str {
        let start = main_src
            .find("fn wire_floating_action_forwarders")
            .expect("forwarder fn must exist");
        let tail = &main_src[start..];
        // The fn ends at the next top-level `fn ` after a sufficiently large body;
        // the array-path helper that follows is the first.
        let end = tail
            .find("\nfn array_path_from_field_key")
            .expect("forwarder fn must be followed by array_path_from_field_key");
        &tail[..end]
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
        let main_src = include_str!("main.rs");
        let menubar = floating_menubar_block(region_src);
        let forwarders = forwarder_block(main_src);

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
            "Instantiate in Scene",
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

        // Instantiate in Scene keeps its kind gate.
        assert!(
            assets_src.contains("enabled: EditorBridge.selected-asset-kind == \"Node File\";"),
            "Instantiate in Scene must stay gated on selected-asset-kind == Node File"
        );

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

        // The right-click TouchArea is gated on the same condition the old button used
        // (node-target, is-removable, not multi-node-selection).
        assert!(
            inspector_src.contains(
                "root.node-target && root.item.is-removable && !root.multi-node-target: TouchArea {"
            ),
            "the right-click TouchArea must be gated on node-target && is-removable && !multi-node-target"
        );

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
        let main_src = include_str!("main.rs");
        let fn_body = |name: &str| {
            let start = main_src
                .find(name)
                .unwrap_or_else(|| panic!("`{name}` not found in main.rs"));
            let len = main_src[start..]
                .find("\n}\n")
                .unwrap_or_else(|| panic!("`{name}`: no top-level closing brace"));
            &main_src[start..start + len]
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

    /// INVARIANT: hierarchy row actions live on a NATIVE right-click context menu,
    /// not the old per-row "..." ellipsis button + hand-rolled PopupWindow. The
    /// ellipsis `NodeActionsButton` and the `node-menu` PopupWindow (with its
    /// detached anchor rectangle) are gone; a single panel-level `ContextMenuArea`
    /// hosts a `Menu` with the same actions, shown programmatically from the row's
    /// right-button branch. This guards the tombstone (no button / no popup) and the
    /// new shape: the Menu carries every action title, the gated items keep their
    /// enabled expressions, and the row right-click selects the node BEFORE `show()`
    /// (the items act on the selection, and the native menu blocks synchronously, so
    /// the select must run first). The "+" create-button popup is a separate
    /// affordance and deliberately stays a PopupWindow.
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

        // The gated items keep their enabled expressions from the popup. Rename's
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

        // Each item fires the same EditorBridge callback the popup row called.
        for call in [
            "EditorBridge.create-node();",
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
        let main_src = include_str!("main.rs");
        let forwarders = forwarder_block(main_src);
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
        let console_src = include_str!("../ui/panels/console.slint");
        let tasks_src = include_str!("../ui/panels/tasks.slint");
        let profiler_src = include_str!("../ui/panels/profiler.slint");
        let play_view_src = include_str!("../ui/panels/play_view.slint");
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
            // Console: action strip + log rows.
            ("console.slint", console_src, 2),
            // Tasks: job rows + footer strip.
            ("tasks.slint", tasks_src, 2),
            // Profiler: controls strip (the detail-column 4px gutters stay).
            ("profiler.slint", profiler_src, 1),
            // Play View: header strip.
            ("play_view.slint", play_view_src, 1),
            // Viewport: bottom status strip.
            ("viewport.slint", viewport_src, 1),
            // Inspector: prefab strip + node footer + asset footer (the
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
            ("console.slint", console_src),
            ("tasks.slint", tasks_src),
            ("profiler.slint", profiler_src),
            ("play_view.slint", play_view_src),
        ] {
            assert!(
                !src.contains("padding-left: Theme.panel-pad-h")
                    && !src.contains("padding-left: Theme.row-pad-h"),
                "{name}: a leading inset still uses panel-pad-h / row-pad-h; \
                 normalize it to Theme.content-inset"
            );
        }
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
        let main_src = include_str!("main.rs");
        let start = main_src
            .find("fn copy_bridge_view_state")
            .expect("copy_bridge_view_state must exist");
        let body = &main_src[start..];
        let end = body
            .find("\nfn ")
            .map(|n| start + n)
            .unwrap_or(main_src.len());
        let body = &main_src[start..end];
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
        let main_src = include_str!("main.rs");
        let forwarders = forwarder_block(main_src);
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
        let main_src = include_str!("main.rs");
        let start = main_src
            .find("fn copy_bridge_view_state")
            .expect("copy_bridge_view_state must exist");
        let body = &main_src[start..];
        let end = body
            .find("\nfn ")
            .map(|n| start + n)
            .unwrap_or(main_src.len());
        let body = &main_src[start..end];
        // Needles assembled at runtime so this test's own source (scanned via
        // include_str! of main.rs) does not contain the contiguous strings.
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
        bridge.set_inspector_target_component_count(1);
        bridge.set_inspector_target_script_count(0);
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
            };
        bridge.set_hierarchy_rows(model(vec![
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
        bridge.set_console_rows(model(vec![
            ConsoleRow {
                level: s("Info"),
                message: s("Loaded world 'chess' (33 nodes)"),
                source: s("editor"),
            },
            ConsoleRow {
                level: s("Warn"),
                message: s("Material 'Wood' missing normal map"),
                source: s("import"),
            },
            ConsoleRow {
                level: s("Error"),
                message: s("Script 'Mover.cs' failed to compile"),
                source: s("scripts"),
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
        // the center tab stack to the Play View and pause so the transport strip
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
        bridge.set_inspector_target_component_count(0);
        bridge.set_inspector_target_script_count(0);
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
        bridge.set_inspector_target_component_count(0);
        bridge.set_inspector_target_script_count(0);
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
}

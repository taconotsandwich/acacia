use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::{ConsoleTracingLayer, LogCollector};
use acacia_editor::host::EditorHost;
use acacia_editor::project::{self, BuildCancelHandle};
use acacia_editor::protocol;
use acacia_editor::recent::LauncherService;
use acacia_editor::service::{
    EditorCommandErrorKind, EditorCommandStatus, EditorJobId, EditorJobStatus, EditorRefreshHint,
};
#[cfg(test)]
use acacia_editor::service::{EditorCommandResult, EditorService};
#[cfg(test)]
use acacia_editor::state::AssetEntry;
use acacia_editor::state::ConsoleEntry;
use glam::Vec3;
use slint::ComponentHandle;
#[cfg(test)]
use slint::Model;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::dock::bind::DockState;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::thumbnails::ThumbnailCache;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::*;
use acacia_editor_manifest::build_builtin_manifest;
use acacia_editor_runtime::RuntimePlayBackend;

mod asset_actions;
mod build_actions;
mod build_jobs;
mod command_helpers;
mod console;
mod console_actions;
mod dock_actions;
mod floating_forwarders;
mod game_view;
mod inspector_actions;
mod inspector_helpers;
mod live_control;
mod live_response;
mod live_route;
mod managed_declarations;
mod model_helpers;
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
mod selection_helpers;
mod shell_actions;
mod smoke_checks;
mod startup_host;
mod startup_packages;
mod surface_sync;
mod timeline_actions;
mod viewport_input;
mod viewport_preview;
mod viewport_reflect;
mod viewport_startup;
mod viewport_surfaces;
mod window_lifecycle;
mod world_actions;
mod world_lifecycle;

use self::asset_actions::wire_asset_actions;
use self::build_actions::wire_build_actions;
use self::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};
#[cfg(test)]
use self::command_helpers::note_settings_apply_on_next_play;
#[cfg(test)]
use self::command_helpers::parse_labels;
use self::console::{
    log_entry_to_console, push_console_entry_synced, push_console_error,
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
use self::inspector_actions::wire_inspector_actions;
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
use self::project_paths::loaded_project_root;
#[cfg(test)]
use self::project_paths::{node_asset_stem, unique_asset_stem};
#[cfg(test)]
use self::project_paths::{
    project_path_matches_current, project_relative_path, save_world_as_filename_seed,
    unique_folder_name, world_open_argument,
};
#[cfg(test)]
use self::project_settings::project_settings_categories;
use self::recent_projects::refresh_recent_project_rows;
use self::script_build::apply_script_build_result_with_live_reload;
use self::shell_actions::wire_shell_actions;
use self::smoke_checks::{smoke_assert_dock_float_round_trip, smoke_assert_inspector_paths};
use self::startup_host::{build_startup_host, startup_project_path};
#[cfg(test)]
use self::startup_packages::missing_editor_packages_for_project;
use self::startup_packages::validate_startup_editor_package_support;
use self::surface_sync::{
    set_is_building_surfaces, sync_all_surfaces, sync_game_view_camera_status_surfaces,
    sync_hints_surfaces, sync_profiler_surfaces,
};
use self::timeline_actions::wire_timeline_actions;
#[cfg(test)]
use self::viewport_input::{play_key_name, play_text_input};
use self::viewport_input::{wire_viewport_input, ViewportInput};
#[cfg(test)]
use self::viewport_preview::ui_document_preview_world;
use self::viewport_preview::{
    sync_asset_preview, sync_authoring_viewport_preview, ViewportPreviewKey,
};
use self::viewport_reflect::reflect_world_to_viewport;
use self::viewport_startup::{
    center_pixel, configure_viewport_project_assets, load_initial_world, summarize,
    viewport_content_ready, viewport_needs_startup_render,
};
use self::viewport_surfaces::{
    asset_preview_size_from_surfaces, game_view_size_from_surfaces,
    sync_asset_preview_frame_surfaces, sync_game_view_frame_surfaces,
    sync_viewport_context_from_dock, sync_viewport_frame_surfaces, sync_viewport_view_mode,
    viewport_size_from_surfaces,
};
use self::window_lifecycle::request_startup_maximize;
use self::world_actions::wire_world_actions;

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

/// The single read-after-write seam for every editor action. Borrows the host
/// mutably, runs the command against the service, captures its refresh hints,
/// then reads a fresh snapshot — all while holding the borrow. The borrow is
/// dropped before `sync_hints` so the panel sync (and any re-entrant UI work it
/// triggers) never observes the `RefCell` as already-borrowed.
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
    wire_world_actions(
        window,
        host,
        play_backend,
        managed_editor,
        viewport_frame_requests,
        asset_preview_frame_requests,
    );

    wire_inspector_actions(
        window,
        host,
        play_backend,
        playing,
        asset_preview_frame_requests,
    );

    wire_project_actions(window, host, project_root, launcher);
    wire_shell_actions(window, host);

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

    wire_timeline_actions(window, host);
    wire_asset_actions(window, host, project_root, renderer);

    wire_console_actions(window, host, renderer);
    wire_profiler_actions(window, profiler_ui, renderer);
}

#[cfg(test)]
mod tests;

/// Headless visual-review harness: renders the full editor chrome through Slint's
/// software renderer and writes a PNG, so the Material-on-Unity restyle can be
/// eyeballed without a display server. Ignored by default because it installs the
/// process-global Slint platform; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_editor_screenshot
#[cfg(test)]
mod screenshot_harness;

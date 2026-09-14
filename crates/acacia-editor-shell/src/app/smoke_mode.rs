use acacia_editor_host::frame_diagnostics::{center_pixel, summarize};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use acacia_editor::{session::EditorSession, state::EditorPanelSnapshot};
use slint::ComponentHandle;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};
use acacia_editor::dock::controller::DockState;
use acacia_editor_host::thumbnails::ThumbnailCache;

use super::app_state::{INITIAL_DOCK_H, INITIAL_DOCK_W, VIEWPORT_HEIGHT, VIEWPORT_WIDTH};
use super::floating_windows::FloatingWindows;
use super::managed_declarations::managed_window_panels;
use super::smoke_checks::{smoke_assert_dock_float_round_trip, smoke_assert_inspector_paths};
use acacia_editor_host::frame_diagnostics::viewport_content_ready;
use acacia_editor_host::viewport_startup::{configure_viewport_project_assets, load_initial_world};

pub(super) fn run_smoke_mode(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    project_root: &Rc<PathBuf>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
    snapshot: &EditorPanelSnapshot,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) -> Result<(), Box<dyn std::error::Error>> {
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
        .filter(|asset| acacia_editor::authoring_source::is_image_path(&asset.path))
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
    dock.set_managed_panels(managed_window_panels(&managed_editor.borrow()));
    dock.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
    crate::dock::bind::push_models(&mut dock, window);
    let bridge = window.global::<EditorBridge>();
    let leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    let splitters = slint::Model::row_count(&bridge.get_dock_splitters());
    let window_menu = slint::Model::row_count(&bridge.get_window_menu());
    println!(
        "acacia-editor-shell smoke: dock leaves={leaves} splitters={splitters} \
     window_menu={window_menu} viewport_mounted={mounted}",
        mounted = dock.is_viewport_mounted(),
    );
    smoke_assert_dock_float_round_trip(&mut dock, window)?;
    smoke_assert_inspector_paths(session, window, floating_windows, thumbnails)?;

    let mut renderer = ViewportRenderer::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
    renderer
        .set_project_import_store(
            project_root.as_ref().to_path_buf(),
            acacia_asset::ImportTarget::default(),
        )
        .map_err(|err| {
            std::io::Error::other(format!(
                "acacia-editor-shell smoke: project import store: {err}"
            ))
        })?;
    renderer.set_project_root(project_root.as_ref().to_path_buf());
    if let Err(err) = configure_viewport_project_assets(&mut renderer, project_root.as_ref()) {
        println!("acacia-editor-shell smoke: viewport runtime assets unavailable: {err}");
    }
    let Some(world) = load_initial_world(&session.borrow())
        .map_err(|err| std::io::Error::other(format!("acacia-editor-shell smoke: {err}")))?
    else {
        return Err(std::io::Error::other(
            "acacia-editor-shell smoke: no startup world could be loaded",
        )
        .into());
    };
    renderer.set_world(&world).map_err(|err| {
        std::io::Error::other(format!(
            "acacia-editor-shell smoke: set_world failed: {err}"
        ))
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
    renderer.set_profiling_enabled(true);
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
    Ok(())
}

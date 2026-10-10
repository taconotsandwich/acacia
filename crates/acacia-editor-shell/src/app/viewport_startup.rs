use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;

use crate::viewport_contract::{ViewportDebugStats, ViewportRenderer};
use crate::MainWindow;

use super::background_work::THUMBNAIL_RENDER_SIZE;
use super::console::{push_console_error, push_missing_runtime_data_notice};
use super::floating_windows::FloatingWindows;
use super::gpu_context::EditorGpuContext;
use super::project_paths::loaded_project_root;
use super::render_coordinator::VisibleRenderers;
use super::viewport_surfaces::sync_viewport_view_mode;

pub(super) struct StartupRenderers {
    visible: VisibleRenderers,
    thumbnail_renderer: ViewportRenderer,
}

impl StartupRenderers {
    pub(super) fn into_domains(self) -> (VisibleRenderers, ViewportRenderer) {
        (self.visible, self.thumbnail_renderer)
    }
}

pub(super) fn create_startup_renderers(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    gpu_context: Option<&EditorGpuContext>,
) -> StartupRenderers {
    let mut renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut asset_preview_renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut play_renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut thumbnail_renderer =
        create_viewport_renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE, gpu_context);

    let active_tool = session.borrow().snapshot().active_tool;
    let index = super::viewport_input::apply_active_tool(&mut renderer, &active_tool);
    super::viewport_surfaces::sync_active_tool_surfaces(window, floating_windows, index);

    if loaded_project_supports_render(session) {
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut renderer,
            "viewport",
        );
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut play_renderer,
            "game view",
        );
        apply_project_renderer_to_game_view(window, session, floating_windows, &mut play_renderer);
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut asset_preview_renderer,
            "asset preview",
        );
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut thumbnail_renderer,
            "model thumbnails",
        );
        load_startup_world(
            window,
            session,
            floating_windows,
            &mut renderer,
            &mut play_renderer,
        );
    }

    StartupRenderers {
        visible: VisibleRenderers {
            viewport: renderer,
            asset_preview: asset_preview_renderer,
            game_view: play_renderer,
        },
        thumbnail_renderer,
    }
}

fn create_viewport_renderer(
    width: u32,
    height: u32,
    gpu_context: Option<&EditorGpuContext>,
) -> ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    if let Some(gpu_context) = gpu_context {
        return ViewportRenderer::new_with_gpu(width, height, gpu_context.gpu().clone());
    }
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let _ = gpu_context;
    ViewportRenderer::new(width, height)
}

fn loaded_project_supports_render(session: &Rc<RefCell<EditorSession>>) -> bool {
    let Some(open_project_root) = loaded_project_root(session) else {
        return true;
    };
    let manifest = match ProjectManifest::load(&open_project_root) {
        Ok(manifest) => manifest,
        Err(err) => {
            tracing::warn!(
                "failed to load project manifest while checking render startup support: {err}"
            );
            return true;
        }
    };
    match manifest.resolve_engine_packages() {
        Ok(packages) => packages.contains("acacia-rendering"),
        Err(err) => {
            tracing::warn!(
                "failed to resolve project packages while checking render startup support: {err}"
            );
            true
        }
    }
}

fn configure_project_assets_for_renderer(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    renderer: &mut ViewportRenderer,
    source: &str,
) {
    let Some(open_project_root) = loaded_project_root(session) else {
        return;
    };
    if let Err(err) = renderer.set_project_import_store(
        open_project_root.clone(),
        acacia_asset::ImportTarget::default(),
    ) {
        push_missing_runtime_data_notice(
            window,
            session,
            floating_windows,
            err.to_string(),
            source,
        );
        return;
    }
    renderer.set_project_root(open_project_root.clone());
    if let Err(err) = configure_viewport_project_assets(renderer, &open_project_root) {
        push_missing_runtime_data_notice(window, session, floating_windows, err, source);
    }
}

/// Give the Game View play-mode parity with built players: compile the project's
/// authored renderer and merge it into the game-view renderer once per project
/// load. Compile or merge failures land in the game-view console rather than
/// failing the editor, and an unauthored project changes nothing.
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn apply_project_renderer_to_game_view(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    play_renderer: &mut ViewportRenderer,
) {
    let Some(open_project_root) = loaded_project_root(session) else {
        return;
    };
    let outcome =
        crate::viewport_world::compile_project_renderer(&open_project_root).and_then(|config| {
            match config {
                Some(config) => play_renderer.apply_authored_renderer(&config),
                None => Ok(()),
            }
        });
    if let Err(err) = outcome {
        push_console_error(
            window,
            session,
            floating_windows,
            format!("game view authored renderer failed: {err}"),
            "game view",
        );
    }
}

/// Without the 3D rendering package there is no authored renderer to compile,
/// so the game view keeps the renderer it was created with.
#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
fn apply_project_renderer_to_game_view(
    _window: &MainWindow,
    _session: &Rc<RefCell<EditorSession>>,
    _floating_windows: &FloatingWindows,
    _play_renderer: &mut ViewportRenderer,
) {
}

fn load_startup_world(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    renderer: &mut ViewportRenderer,
    play_renderer: &mut ViewportRenderer,
) {
    match load_initial_world(session) {
        Ok(Some(world)) => {
            let loaded_viewport_mode = match renderer.set_world(&world) {
                Ok(()) => Some(renderer.view_mode()),
                Err(err) => {
                    push_console_error(
                        window,
                        session,
                        floating_windows,
                        format!("viewport world load failed: {err}"),
                        "viewport",
                    );
                    None
                }
            };
            if let Some(mode) = loaded_viewport_mode {
                sync_viewport_view_mode(window, floating_windows, mode);
            }
            if let Err(err) = play_renderer.reload_runtime_world(&world) {
                push_console_error(
                    window,
                    session,
                    floating_windows,
                    format!("game view world load failed: {err}"),
                    "game view",
                );
            }
        }
        Ok(None) => {}
        Err(err) => {
            push_console_error(
                window,
                session,
                floating_windows,
                format!("viewport world load failed: {err}"),
                "viewport",
            );
        }
    }
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the session.
pub(super) fn load_initial_world(
    session: &Rc<RefCell<EditorSession>>,
) -> Result<Option<NodeFile>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        let world = acacia_node::parse_node_file(&text)
            .map_err(|err| format!("failed to parse ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        return Ok(Some(world));
    }
    match session.borrow().to_node_file() {
        Ok(world) => Ok(Some(world)),
        Err(err) => Err(format!("could not serialize the editor world: {err}")),
    }
}

pub(super) fn configure_viewport_project_assets(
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
            project_root.join("builds").display()
        )),
    }
}

fn project_runtime_data_dir(project_root: &Path) -> Option<PathBuf> {
    let triple = host_target_triple()?;
    let build_root = project_root.join("builds").join(triple);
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

pub(super) fn viewport_content_ready(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 || stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    !expects_2d_content
        || stats.prepared_viewable_atlases > 0
        || stats.prepared_tile_viewable_atlases > 0
}

/// Non-blank flag + mean luminance (0..=1) of a tightly packed RGBA8 buffer, used
/// by smoke mode to report whether the viewport rendered visible content.
pub(super) fn summarize(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.as_chunks::<4>().0 {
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

/// Read the center pixel's RGBA from a tightly packed RGBA8 buffer.
pub(super) fn center_pixel(bytes: &[u8], width: u32, height: u32) -> [u8; 4] {
    let cx = width / 2;
    let cy = height / 2;
    let idx = ((cy * width + cx) * 4) as usize;
    if idx + 4 <= bytes.len() {
        [bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3]]
    } else {
        [0, 0, 0, 0]
    }
}

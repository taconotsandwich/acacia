use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;

use crate::viewport_contract::{ViewportDebugStats, ViewportRenderer};
use crate::MainWindow;

use super::console::{push_console_error, push_missing_runtime_data_notice};
use super::gpu_context::EditorGpuContext;
use super::model_thumbnails::THUMBNAIL_RENDER_SIZE;
use super::project_paths::loaded_project_root;
use super::viewport_surfaces::sync_viewport_view_mode;

pub(super) struct StartupRenderers {
    pub(super) renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) asset_preview_renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) play_renderer: Rc<RefCell<ViewportRenderer>>,
    /// Dedicated small (128x128) offscreen renderer that draws rendered 3D
    /// thumbnails for imported models (C5).
    pub(super) thumbnail_renderer: Rc<RefCell<ViewportRenderer>>,
}

pub(super) fn create_startup_renderers(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    gpu_context: Option<&EditorGpuContext>,
) -> StartupRenderers {
    let renderer = Rc::new(RefCell::new(create_viewport_renderer(
        super::VIEWPORT_WIDTH,
        super::VIEWPORT_HEIGHT,
        gpu_context,
    )));
    let asset_preview_renderer = Rc::new(RefCell::new(create_viewport_renderer(
        super::VIEWPORT_WIDTH,
        super::VIEWPORT_HEIGHT,
        gpu_context,
    )));
    let play_renderer = Rc::new(RefCell::new(create_viewport_renderer(
        super::VIEWPORT_WIDTH,
        super::VIEWPORT_HEIGHT,
        gpu_context,
    )));
    let thumbnail_renderer = Rc::new(RefCell::new(create_viewport_renderer(
        THUMBNAIL_RENDER_SIZE,
        THUMBNAIL_RENDER_SIZE,
        gpu_context,
    )));

    if loaded_project_supports_render(host) {
        configure_project_assets_for_renderer(window, host, &renderer, "viewport");
        configure_project_assets_for_renderer(window, host, &play_renderer, "game view");
        configure_project_assets_for_renderer(
            window,
            host,
            &asset_preview_renderer,
            "asset preview",
        );
        configure_project_assets_for_renderer(
            window,
            host,
            &thumbnail_renderer,
            "model thumbnails",
        );
        load_startup_world(window, host, &renderer, &play_renderer);
    }

    StartupRenderers {
        renderer,
        asset_preview_renderer,
        play_renderer,
        thumbnail_renderer,
    }
}

fn create_viewport_renderer(
    width: u32,
    height: u32,
    gpu_context: Option<&EditorGpuContext>,
) -> ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-render")]
    if let Some(gpu_context) = gpu_context {
        return ViewportRenderer::new_with_gpu(width, height, gpu_context.gpu().clone());
    }
    #[cfg(not(feature = "editor-package-acacia-render"))]
    let _ = gpu_context;
    ViewportRenderer::new(width, height)
}

fn loaded_project_supports_render(host: &Rc<RefCell<EditorHost>>) -> bool {
    let Some(open_project_root) = loaded_project_root(host) else {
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
        Ok(packages) => packages.contains("acacia-render"),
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
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    source: &str,
) {
    let Some(open_project_root) = loaded_project_root(host) else {
        return;
    };
    let mut renderer = renderer.borrow_mut();
    renderer.set_mesh_cache_dir(
        acacia_asset::project_import_cache_dir(&open_project_root).join("desktop"),
    );
    renderer.set_project_root(open_project_root.clone());
    if let Err(err) = configure_viewport_project_assets(&mut renderer, &open_project_root) {
        push_missing_runtime_data_notice(window, host, err, source);
    }
}

fn load_startup_world(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    match load_initial_world(host) {
        Ok(Some(world)) => {
            let loaded_viewport_mode = {
                let mut renderer = renderer.borrow_mut();
                match renderer.set_world(&world) {
                    Ok(()) => Some(renderer.view_mode()),
                    Err(err) => {
                        push_console_error(
                            window,
                            host,
                            format!("viewport world load failed: {err}"),
                            "viewport",
                        );
                        None
                    }
                }
            };
            if let Some(mode) = loaded_viewport_mode {
                sync_viewport_view_mode(window, mode);
            }
            if let Err(err) = play_renderer.borrow_mut().reload_runtime_world(&world) {
                push_console_error(
                    window,
                    host,
                    format!("game view world load failed: {err}"),
                    "game view",
                );
            }
        }
        Ok(None) => {}
        Err(err) => {
            push_console_error(
                window,
                host,
                format!("viewport world load failed: {err}"),
                "viewport",
            );
        }
    }
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the host.
pub(super) fn load_initial_world(
    host: &Rc<RefCell<EditorHost>>,
) -> Result<Option<NodeFile>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        let world = acacia_node::parse_node_file(&text)
            .map_err(|err| format!("failed to parse ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        return Ok(Some(world));
    }
    match host.borrow().service().to_node_file() {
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

pub(super) fn viewport_content_ready(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 || stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    !expects_2d_content
        || stats.prepared_viewable_atlases > 0
        || stats.prepared_tile_viewable_atlases > 0
}

pub(super) fn viewport_needs_startup_render(stats: &ViewportDebugStats) -> bool {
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
pub(super) fn summarize(pixels: &[u8]) -> (bool, f32) {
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
